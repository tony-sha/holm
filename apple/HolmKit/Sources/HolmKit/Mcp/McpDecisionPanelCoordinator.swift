import Foundation
import Observation

/// Thread-safe handle allowing a `@MainActor` coordinator to cancel its background
/// countdown task cleanly from `nonisolated deinit` under Swift 6 strict concurrency.
private final class McpPanelTaskHandle: @unchecked Sendable {
    private let lock = NSLock()
    private var task: Task<Void, Never>?

    func replace(_ newTask: Task<Void, Never>?) {
        lock.lock()
        let old = task
        task = newTask
        lock.unlock()
        old?.cancel()
    }

    func cancel() {
        replace(nil)
    }

    var isRunning: Bool {
        lock.lock()
        defer { lock.unlock() }
        return task != nil
    }
}

/// Platform-agnostic `@MainActor` state machine driving the bidirectional MCP decision panel.
///
/// Manages:
/// - FIFO queue of pending requests (`pendingRequests`)
/// - Per-request field drafts, comments, and validation errors
/// - `[weak self]` 1s countdown & auto-dismiss task that runs ONLY while requests are pending
/// - Focus-safe arrival callback (`onNewRequestArrived`) fired strictly once per unseen `requestId`
/// - Anti-self-wake hook (`onDidMutateLocalPanelTable`) invoked immediately after any local panel write
@Observable
@MainActor
public final class McpDecisionPanelCoordinator {
    public private(set) var pendingRequests: [McpPanelRequestRecord] = []
    public private(set) var activeIndex: Int = 0
    public private(set) var decodedPayloads: [String: McpPanelPayload] = [:]
    public var draftValuesByRequestId: [String: [String: McpPanelFieldDraft]] = [:]
    public var commentByRequestId: [String: String] = [:]
    public var selectionsByRequestId: [String: [String: [String]]] = [:]
    public var annotationsByRequestId: [String: [McpPanelAnnotation]] = [:]
    public var customChoiceTextByRequestId: [String: [String: String]] = [:]
    public private(set) var fieldErrorsByRequestId: [String: [String: String]] = [:]
    public private(set) var isSubmitting: Bool = false
    public private(set) var errorBanner: String?
    public private(set) var currentNowMs: Int64

    public var onDidMutateLocalPanelTable: (@MainActor () -> Void)?
    public var onOpenIsland: (@MainActor (String) -> Void)?
    public var onNewRequestArrived: (@MainActor (McpPanelRequestRecord) -> Void)?
    public var onAllRequestsDismissed: (@MainActor () -> Void)?
    /// Invoked instead of writing to SQLite when a request was presented via `presentLocalDemo(_:)`.
    public var localDemoHandler: (@MainActor (_ requestId: String, _ status: String, _ responseJson: String?) -> Void)?

    private let engineService: HolmEngineService
    private let pollInterval: TimeInterval
    private let nowMsProvider: @Sendable () -> Int64
    private var seenRequestIds: Set<String> = []
    private var localDemoRequestIds: Set<String> = []
    private let countdownTaskHandle = McpPanelTaskHandle()
    @ObservationIgnored private var inFlightRefreshTask: Task<Void, Never>?
    @ObservationIgnored private var needsAnotherRefresh: Bool = false

    public init(
        engineService: HolmEngineService,
        pollInterval: TimeInterval = 1.0,
        nowMsProvider: @escaping @Sendable () -> Int64 = { Int64(Date().timeIntervalSince1970 * 1000) }
    ) {
        self.engineService = engineService
        self.pollInterval = max(0.02, pollInterval)
        self.nowMsProvider = nowMsProvider
        self.currentNowMs = nowMsProvider()
    }

    deinit {
        countdownTaskHandle.cancel()
    }

    public var activeRequest: McpPanelRequestRecord? {
        guard !pendingRequests.isEmpty else { return nil }
        let clamped = min(max(0, activeIndex), pendingRequests.count - 1)
        return pendingRequests[clamped]
    }

    public var activePayload: McpPanelPayload? {
        guard let req = activeRequest else { return nil }
        return decodedPayloads[req.requestId]
    }

    public var activeRemainingSeconds: Int {
        guard let req = activeRequest else { return 0 }
        let diffMs = max(0, req.expiresAtMs - currentNowMs)
        return Int((diffMs + 999) / 1000)
    }

    public var isCountdownLoopRunning: Bool {
        countdownTaskHandle.isRunning
    }

    public nonisolated func stopCountdownLoop() {
        countdownTaskHandle.cancel()
    }

    /// Expires stale rows, reloads the FIFO pending queue from SQLite, preserves active user drafts,
    /// fires `onNewRequestArrived` ONLY for genuinely new request IDs, and starts/stops the 1s loop.
    ///
    /// Overlapping callers coalesce into a single serialized refresh loop so concurrent ticks and
    /// submit/cancel reloads can never apply stale snapshots out of order or double-fire
    /// `onAllRequestsDismissed`.
    public func refreshPendingRequests() async {
        if let existing = inFlightRefreshTask {
            needsAnotherRefresh = true
            await existing.value
            return
        }

        let task = Task { @MainActor [weak self] in
            guard let self else { return }
            defer { self.inFlightRefreshTask = nil }
            repeat {
                self.needsAnotherRefresh = false
                await self.performSingleRefresh()
            } while self.needsAnotherRefresh
        }
        inFlightRefreshTask = task
        await task.value
    }

    private func performSingleRefresh() async {
        let nowMs = nowMsProvider()
        currentNowMs = nowMs

        do {
            let expiredCount = try await engineService.dismissAllExpiredMcpPanelRequests(nowMs: nowMs)
            if expiredCount > 0 {
                onDidMutateLocalPanelTable?()
            }
            let fresh = try await engineService.listPendingMcpPanelRequests(nowMs: nowMs)
            applyPendingQueue(fresh)
        } catch {
            // Keep existing state on transient read errors; next tick will reconcile.
        }
    }

    /// Convenience helper for previews and offscreen visual tests to inspect a single snapshot
    /// without starting background polling.
    public func loadSnapshotForDisplay(_ records: [McpPanelRequestRecord], nowMs: Int64) {
        currentNowMs = nowMs
        applyPendingQueue(records, startCountdown: false)
    }

    /// Presents an in-process demonstration panel without writing to SQLite or starting DB polling.
    public func presentLocalDemo(_ record: McpPanelRequestRecord) {
        currentNowMs = nowMsProvider()
        seenRequestIds.remove(record.requestId)
        localDemoRequestIds.insert(record.requestId)
        applyPendingQueue([record], startCountdown: false)
    }

    public func selectPrevious() {
        guard pendingRequests.count > 1 else { return }
        activeIndex = max(0, activeIndex - 1)
        errorBanner = nil
    }

    public func selectNext() {
        guard pendingRequests.count > 1 else { return }
        activeIndex = min(pendingRequests.count - 1, activeIndex + 1)
        errorBanner = nil
    }

    public func draftValue(for requestId: String, field: McpPanelField) -> McpPanelFieldDraft {
        draftValuesByRequestId[requestId]?[field.id] ?? McpPanelFieldDraft.initial(for: field)
    }

    public func setTextDraft(_ text: String, for requestId: String, fieldId: String) {
        var map = draftValuesByRequestId[requestId] ?? [:]
        var entry = map[fieldId] ?? McpPanelFieldDraft()
        entry.textValue = text
        map[fieldId] = entry
        draftValuesByRequestId[requestId] = map
        fieldErrorsByRequestId[requestId]?[fieldId] = nil
    }

    public func setBoolDraft(_ flag: Bool, for requestId: String, fieldId: String) {
        var map = draftValuesByRequestId[requestId] ?? [:]
        var entry = map[fieldId] ?? McpPanelFieldDraft()
        entry.boolValue = flag
        map[fieldId] = entry
        draftValuesByRequestId[requestId] = map
        fieldErrorsByRequestId[requestId]?[fieldId] = nil
    }

    public func setComment(_ text: String, for requestId: String) {
        commentByRequestId[requestId] = text
    }

    public func selectedIds(for requestId: String, sectionId: String) -> Set<String> {
        Set(selectionsByRequestId[requestId]?[sectionId] ?? [])
    }

    public func toggleSelection(optionId: String, sectionId: String, multi: Bool, for requestId: String) {
        var perSection = selectionsByRequestId[requestId] ?? [:]
        var current = perSection[sectionId] ?? []
        if multi {
            if let idx = current.firstIndex(of: optionId) {
                current.remove(at: idx)
            } else {
                current.append(optionId)
            }
        } else {
            current = [optionId]
        }
        perSection[sectionId] = current
        selectionsByRequestId[requestId] = perSection

        let customId = McpPanelChoiceCardsSpec.customOptionId
        if !current.contains(customId) {
            removeCustomChoiceAnnotation(sectionId: sectionId, for: requestId)
        } else if optionId == customId {
            let trimmed = customChoiceText(for: requestId, sectionId: sectionId)
                .trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty {
                upsertItemAnnotation(sectionId: sectionId, targetId: customId, note: trimmed, for: requestId)
            }
        }
    }

    public func customChoiceText(for requestId: String, sectionId: String) -> String {
        customChoiceTextByRequestId[requestId]?[sectionId] ?? ""
    }

    public func setCustomChoiceText(_ text: String, sectionId: String, multi: Bool, for requestId: String) {
        let bounded = String(text.prefix(300))
        var map = customChoiceTextByRequestId[requestId] ?? [:]
        map[sectionId] = bounded
        customChoiceTextByRequestId[requestId] = map

        let customId = McpPanelChoiceCardsSpec.customOptionId
        let trimmed = bounded.trimmingCharacters(in: .whitespacesAndNewlines)
        var perSection = selectionsByRequestId[requestId] ?? [:]
        var current = perSection[sectionId] ?? []

        if !trimmed.isEmpty {
            if multi {
                if !current.contains(customId) {
                    current.append(customId)
                }
            } else {
                current = [customId]
            }
            perSection[sectionId] = current
            selectionsByRequestId[requestId] = perSection
            upsertItemAnnotation(sectionId: sectionId, targetId: customId, note: trimmed, for: requestId)
        } else {
            current.removeAll { $0 == customId }
            perSection[sectionId] = current
            selectionsByRequestId[requestId] = perSection
            removeCustomChoiceAnnotation(sectionId: sectionId, for: requestId)
        }
    }

    public func upsertItemAnnotation(sectionId: String, targetId: String, note: String, for requestId: String) {
        let bounded = String(note.trimmingCharacters(in: .whitespacesAndNewlines).prefix(300))
        guard !bounded.isEmpty else {
            var list = annotationsByRequestId[requestId] ?? []
            list.removeAll { $0.sectionId == sectionId && $0.targetType == "item" && $0.targetId == targetId }
            annotationsByRequestId[requestId] = list
            return
        }
        var list = annotationsByRequestId[requestId] ?? []
        if let idx = list.firstIndex(where: { $0.sectionId == sectionId && $0.targetType == "item" && $0.targetId == targetId }) {
            let existing = list[idx]
            list[idx] = McpPanelAnnotation(
                sectionId: sectionId,
                targetType: "item",
                targetId: targetId,
                x: nil,
                y: nil,
                note: bounded,
                id: existing.id
            )
        } else if list.count < 30 {
            list.append(
                McpPanelAnnotation(
                    sectionId: sectionId,
                    targetType: "item",
                    targetId: targetId,
                    x: nil,
                    y: nil,
                    note: bounded
                )
            )
        }
        annotationsByRequestId[requestId] = list
    }

    private func removeCustomChoiceAnnotation(sectionId: String, for requestId: String) {
        let customId = McpPanelChoiceCardsSpec.customOptionId
        var list = annotationsByRequestId[requestId] ?? []
        list.removeAll { $0.sectionId == sectionId && $0.targetType == "item" && $0.targetId == customId }
        annotationsByRequestId[requestId] = list
    }

    public func annotations(for requestId: String) -> [McpPanelAnnotation] {
        annotationsByRequestId[requestId] ?? []
    }

    public func addAnnotation(_ annotation: McpPanelAnnotation, for requestId: String) {
        var list = annotationsByRequestId[requestId] ?? []
        guard list.count < 30 else { return }
        list.append(annotation)
        annotationsByRequestId[requestId] = list
    }

    public func removeAnnotation(_ annotation: McpPanelAnnotation, for requestId: String) {
        var list = annotationsByRequestId[requestId] ?? []
        list.removeAll { $0.id == annotation.id }
        annotationsByRequestId[requestId] = list
    }

    public func openActiveIsland() {
        let targetId = activeRequest?.islandId ?? activePayload?.islandId
        guard let islandId = targetId, !islandId.isEmpty else { return }
        onOpenIsland?(islandId)
    }

    /// Submits an action button for the currently active request.
    /// Destructive actions bypass required-field validation so the user can always reject cleanly.
    @discardableResult
    public func submitAction(_ action: McpPanelAction, isEnglish: Bool) async -> Bool {
        guard !isSubmitting, let req = activeRequest, let payload = activePayload else {
            return false
        }

        let drafts = draftValuesByRequestId[req.requestId] ?? [:]
        let typedValues: [String: McpPanelFieldValue]

        if action.style == .destructive {
            fieldErrorsByRequestId[req.requestId] = [:]
            typedValues = McpPanelPayloadValidator.collectBestEffortValues(payload: payload, drafts: drafts)
        } else {
            let outcome = McpPanelPayloadValidator.validate(
                payload: payload,
                drafts: drafts,
                isEnglish: isEnglish
            )
            fieldErrorsByRequestId[req.requestId] = outcome.errors
            guard outcome.isValid else {
                errorBanner = isEnglish
                    ? "Please check the highlighted fields before continuing."
                    : "请先完善标红的必填项。"
                return false
            }
            typedValues = outcome.typedValues
        }

        if localDemoRequestIds.contains(req.requestId) {
            isSubmitting = true
            errorBanner = nil
            defer { isSubmitting = false }
            do {
                let comment = payload.allowComment ? commentByRequestId[req.requestId] : nil
                let selections = selectionsByRequestId[req.requestId] ?? [:]
                let annotations = annotationsByRequestId[req.requestId] ?? []
                let responseJson = try McpPanelPayloadValidator.encodeResponseJson(
                    actionId: action.id,
                    actionLabel: action.label,
                    values: typedValues,
                    comment: comment,
                    selections: selections,
                    annotations: annotations
                )
                localDemoRequestIds.remove(req.requestId)
                localDemoHandler?(req.requestId, "submitted", responseJson)
                let remaining = pendingRequests.filter { $0.requestId != req.requestId }
                applyPendingQueue(remaining, startCountdown: false)
                return true
            } catch {
                errorBanner = isEnglish
                    ? "Could not encode demo response."
                    : "演示回复编码失败。"
                return false
            }
        }

        isSubmitting = true
        errorBanner = nil
        defer { isSubmitting = false }

        do {
            let comment = payload.allowComment ? commentByRequestId[req.requestId] : nil
            let selections = selectionsByRequestId[req.requestId] ?? [:]
            let annotations = annotationsByRequestId[req.requestId] ?? []
            let responseJson = try McpPanelPayloadValidator.encodeResponseJson(
                actionId: action.id,
                actionLabel: action.label,
                values: typedValues,
                comment: comment,
                selections: selections,
                annotations: annotations
            )
            let nowMs = nowMsProvider()
            let committed = try await engineService.resolveMcpPanelRequest(
                requestId: req.requestId,
                status: "submitted",
                responseJson: responseJson,
                nowMs: nowMs
            )
            onDidMutateLocalPanelTable?()
            await refreshPendingRequests()
            return committed
        } catch {
            errorBanner = isEnglish
                ? "Could not send your response. Please try again."
                : "发送回复失败，请重试。"
            return false
        }
    }

    /// Cancels the currently active request (triggered by Cancel button, Esc, or closing the panel).
    @discardableResult
    public func cancelActiveRequest() async -> Bool {
        guard !isSubmitting, let req = activeRequest else {
            return false
        }
        if localDemoRequestIds.contains(req.requestId) {
            localDemoRequestIds.remove(req.requestId)
            let cancelledJson = #"{"status":"cancelled","reason":"user_cancelled"}"#
            localDemoHandler?(req.requestId, "cancelled", cancelledJson)
            let remaining = pendingRequests.filter { $0.requestId != req.requestId }
            applyPendingQueue(remaining, startCountdown: false)
            return true
        }
        isSubmitting = true
        errorBanner = nil
        defer { isSubmitting = false }

        do {
            let nowMs = nowMsProvider()
            let committed = try await engineService.resolveMcpPanelRequest(
                requestId: req.requestId,
                status: "cancelled",
                responseJson: nil,
                nowMs: nowMs
            )
            onDidMutateLocalPanelTable?()
            await refreshPendingRequests()
            return committed
        } catch {
            return false
        }
    }

    private func applyPendingQueue(
        _ fresh: [McpPanelRequestRecord],
        startCountdown: Bool = true
    ) {
        let wasEmpty = pendingRequests.isEmpty
        let previousActiveId = activeRequest?.requestId
        let freshIds = Set(fresh.map(\.requestId))
        var newlyArrived: [McpPanelRequestRecord] = []

        for req in fresh {
            if decodedPayloads[req.requestId] == nil {
                let payload = McpPanelPayload.decode(
                    from: req.payloadJson,
                    fallbackTitle: req.title,
                    fallbackSummary: req.summary,
                    fallbackPanelKind: req.panelKind
                )
                decodedPayloads[req.requestId] = payload
                var initialDrafts: [String: McpPanelFieldDraft] = [:]
                for field in payload.fields {
                    initialDrafts[field.id] = McpPanelFieldDraft.initial(for: field)
                }
                draftValuesByRequestId[req.requestId] = initialDrafts
                commentByRequestId[req.requestId] = ""
                fieldErrorsByRequestId[req.requestId] = [:]
                var initialSelections: [String: [String]] = [:]
                for (idx, sec) in payload.sections.enumerated() {
                    if let cards = sec.choiceCards {
                        let defaults = cards.options.filter(\.defaultSelected).map(\.id)
                        if !defaults.isEmpty {
                            initialSelections[sec.resolvedId(at: idx)] = defaults
                        }
                    }
                }
                selectionsByRequestId[req.requestId] = initialSelections
                annotationsByRequestId[req.requestId] = []
                customChoiceTextByRequestId[req.requestId] = [:]
            }
            if !seenRequestIds.contains(req.requestId) {
                seenRequestIds.insert(req.requestId)
                newlyArrived.append(req)
            }
        }

        // Prune resolved / disappeared requests so memory stays bounded.
        for existingId in Array(decodedPayloads.keys) where !freshIds.contains(existingId) {
            decodedPayloads.removeValue(forKey: existingId)
            draftValuesByRequestId.removeValue(forKey: existingId)
            commentByRequestId.removeValue(forKey: existingId)
            selectionsByRequestId.removeValue(forKey: existingId)
            annotationsByRequestId.removeValue(forKey: existingId)
            customChoiceTextByRequestId.removeValue(forKey: existingId)
            fieldErrorsByRequestId.removeValue(forKey: existingId)
        }

        pendingRequests = fresh
        if let previousActiveId, let idx = fresh.firstIndex(where: { $0.requestId == previousActiveId }) {
            activeIndex = idx
        } else {
            activeIndex = 0
        }

        if fresh.isEmpty {
            countdownTaskHandle.cancel()
            errorBanner = nil
            if !wasEmpty {
                onAllRequestsDismissed?()
            }
        } else {
            if startCountdown, !countdownTaskHandle.isRunning {
                startCountdownLoop()
            }
            if let firstNew = newlyArrived.first {
                onNewRequestArrived?(firstNew)
            }
        }
    }

    private func startCountdownLoop() {
        let interval = pollInterval
        let task = Task { @MainActor [weak self] in
            let nanos = UInt64(max(20_000_000, interval * 1_000_000_000))
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: nanos)
                guard !Task.isCancelled, let self else { break }
                if self.pendingRequests.isEmpty {
                    break
                }
                await self.refreshPendingRequests()
            }
        }
        countdownTaskHandle.replace(task)
    }
}
