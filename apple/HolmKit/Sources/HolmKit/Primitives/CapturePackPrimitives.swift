import Foundation
import Observation
import SwiftUI

// MARK: - Capture Pack Shared Palettes (WCAG AA Light & Dark)

enum CapturePackPalette {
    /// Soft emerald highlight for 1.2s AI-filled field flash and single-line AI bar tint.
    static func softGreenFill(for colorScheme: ColorScheme) -> Color {
        Color(red: 0.13, green: 0.68, blue: 0.42).opacity(colorScheme == .dark ? 0.18 : 0.09)
    }

    static func softGreenBorder(for colorScheme: ColorScheme) -> Color {
        Color(red: 0.13, green: 0.68, blue: 0.42).opacity(colorScheme == .dark ? 0.65 : 0.55)
    }

    static func softGreenInk(for colorScheme: ColorScheme) -> Color {
        colorScheme == .dark
            ? Color(red: 0.42, green: 0.88, blue: 0.64)
            : Color(red: 0.07, green: 0.47, blue: 0.28)
    }

    /// Warm editorial paper surface for `InlineComposer` and `PromptStarter`.
    static func warmPaperFill(for colorScheme: ColorScheme) -> Color {
        colorScheme == .dark
            ? Color(red: 0.16, green: 0.15, blue: 0.13)
            : Color(red: 0.992, green: 0.980, blue: 0.955)
    }

    static func warmPaperBorder(for colorScheme: ColorScheme) -> Color {
        colorScheme == .dark
            ? Color(red: 0.36, green: 0.32, blue: 0.26).opacity(0.75)
            : Color(red: 0.82, green: 0.76, blue: 0.66).opacity(0.80)
    }

    /// Warm amber-terracotta 2pt frame for `NaturalDraftCard` editable preview confirmation card.
    static func naturalDraftBorder(for colorScheme: ColorScheme) -> Color {
        colorScheme == .dark
            ? Color(red: 0.93, green: 0.66, blue: 0.32).opacity(0.78)
            : Color(red: 0.84, green: 0.52, blue: 0.18).opacity(0.72)
    }

    static func naturalDraftFill(for colorScheme: ColorScheme) -> Color {
        colorScheme == .dark
            ? Color(red: 0.20, green: 0.16, blue: 0.12).opacity(0.85)
            : Color(red: 1.0, green: 0.975, blue: 0.935)
    }
}

// MARK: - Canvas-Level Form Prefill Coordinator (`PromptStarter` -> `InlineComposer`)

public struct FormPrefillRequest: Equatable, Sendable {
    public let nonce: UInt64
    public let targetFormId: String
    public let prefillValues: [String: HolmValue]
    public let promptTitle: String?

    public init(
        nonce: UInt64,
        targetFormId: String,
        prefillValues: [String: HolmValue],
        promptTitle: String? = nil
    ) {
        self.nonce = nonce
        self.targetFormId = targetFormId
        self.prefillValues = prefillValues
        self.promptTitle = promptTitle
    }
}

/// Ephemeral canvas-level coordinator allowing a `PromptStarter` card inside an `EmptyState`
/// to expand and prefill a sibling `InlineComposer` form on the same page (zero SQLite writes).
@Observable
@MainActor
public final class HolmFormPrefillCoordinator {
    public private(set) var pendingRequest: FormPrefillRequest?
    private var nextNonce: UInt64 = 0

    public init() {}

    @discardableResult
    public func dispatch(
        targetFormId: String,
        prefillValues: [String: HolmValue],
        promptTitle: String? = nil
    ) -> UInt64 {
        nextNonce &+= 1
        pendingRequest = FormPrefillRequest(
            nonce: nextNonce,
            targetFormId: targetFormId,
            prefillValues: prefillValues,
            promptTitle: promptTitle
        )
        return nextNonce
    }

    public func consume(nonce: UInt64) {
        if pendingRequest?.nonce == nonce {
            pendingRequest = nil
        }
    }

    public func clear() {
        pendingRequest = nil
    }
}

private struct HolmFormPrefillCoordinatorKey: EnvironmentKey {
    static let defaultValue: HolmFormPrefillCoordinator? = nil
}

public extension EnvironmentValues {
    var holmFormPrefillCoordinator: HolmFormPrefillCoordinator? {
        get { self[HolmFormPrefillCoordinatorKey.self] }
        set { self[HolmFormPrefillCoordinatorKey.self] = newValue }
    }
}

// MARK: - Pure Testable Policies (Prefill, InlineComposer, Error Resolver, Starter Prompts, Sortable)

public enum HolmFormPrefillPolicy {
    /// Applies `prefillValues` to `draftStore` for `formKey` with overwrite protection:
    /// - Strips `systemFields`.
    /// - If the user already typed unsaved handwritten text (`title` / `body` / user-edited text),
    ///   ONLY fills fields that are currently empty (or untouched implicit enum/date/toggle defaults),
    ///   never overwriting handwritten body or title!
    /// - Returns the field name that should receive focus next (preferring an empty `body` field,
    ///   otherwise the first empty visible text field).
    @MainActor
    @discardableResult
    public static func applyPrefill(
        prefillValues: [String: HolmValue],
        children: [FlatResolvedNode],
        formKey: FormDraftKey,
        draftStore: FormDraftStore,
        smartFormState: SmartFormState? = nil,
        systemFields: Set<String> = []
    ) -> String? {
        var propsByField: [String: (nodeId: String, props: FieldInputProps)] = [:]
        var orderedFields: [FieldInputProps] = []
        for child in children {
            if case let .fieldInput(props) = child.kind {
                propsByField[props.field] = (child.irNodeId, props)
                orderedFields.append(props)
            }
        }

        // Detect existing unsaved handwritten text in title/body or any text field.
        let hasHandwrittenContent = orderedFields.contains { field in
            guard field.fieldType == .text || field.role == .title || field.role == .body else {
                return false
            }
            let current = draftStore.value(for: formKey, field: field.field)
            return !SmartFormFieldMath.isEffectivelyEmpty(current)
        }

        for (field, rawValue) in prefillValues {
            guard !systemFields.contains(field),
                  let info = propsByField[field]
            else { continue }

            let existing = draftStore.value(for: formKey, field: field)
            let isExistingNonEmpty = !SmartFormFieldMath.isEffectivelyEmpty(existing)
            let isImplicitControl: Bool = {
                switch info.props.fieldType {
                case .enumOptions, .date, .datetime, .toggle: return true
                case .text, .integer, .number: return false
                }
            }()
            let userTouched = smartFormState?.userEditedFields.contains(field) ?? false

            if hasHandwrittenContent {
                // Overwrite protection: never replace non-empty text/numeric or user-touched fields.
                if isExistingNonEmpty && (!isImplicitControl || userTouched) {
                    continue
                }
            }

            let clamped = SmartFormFieldMath.clampValue(rawValue, props: info.props)
            if case .enumOptions = info.props.fieldType,
               !SmartFormFieldMath.isValidFieldValue(clamped, for: info.props) {
                continue
            }
            draftStore.setValue(clamped, for: formKey, field: field, nodeId: info.nodeId)
        }

        // Pick focus target: prefer an empty `.body` field, otherwise first empty text/numeric field.
        if let emptyBody = orderedFields.first(where: {
            $0.role == .body && SmartFormFieldMath.isEffectivelyEmpty(draftStore.value(for: formKey, field: $0.field))
        }) {
            return emptyBody.field
        }
        if let firstEmptyText = orderedFields.first(where: {
            ($0.fieldType == .text || $0.fieldType == .number || $0.fieldType == .integer)
                && SmartFormFieldMath.isEffectivelyEmpty(draftStore.value(for: formKey, field: $0.field))
        }) {
            return firstEmptyText.field
        }
        return orderedFields.first(where: { $0.role == .body })?.field
            ?? orderedFields.first(where: { $0.role == .title })?.field
    }
}

public enum HolmInlineComposerPolicy {
    public static let autoTitleMaxCharacters = 14

    /// Derives a calm fallback title from the first 14 Unicode characters of trimmed, single-line body text.
    public static func deriveAutoTitle(from body: String) -> String {
        let collapsed = body
            .replacingOccurrences(of: "\r\n", with: " ")
            .replacingOccurrences(of: "\n", with: " ")
            .replacingOccurrences(of: "\r", with: " ")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        guard !collapsed.isEmpty else { return "" }
        return String(collapsed.prefix(autoTitleMaxCharacters))
    }

    /// Identifies the primary title and body fields in an `InlineComposer` form.
    public static func locateTitleAndBody(
        in children: [FlatResolvedNode]
    ) -> (title: (nodeId: String, props: FieldInputProps)?, body: (nodeId: String, props: FieldInputProps)?) {
        let inputs: [(nodeId: String, props: FieldInputProps)] = children.compactMap { child in
            guard case let .fieldInput(p) = child.kind else { return nil }
            return (child.irNodeId, p)
        }
        let title = inputs.first(where: { $0.props.role == .title })
            ?? inputs.first(where: { $0.props.fieldType == .text && !$0.props.isMultilineText })
        let body = inputs.first(where: { $0.props.role == .body })
            ?? inputs.first(where: { $0.props.isMultilineText && $0.nodeId != title?.nodeId })
        return (title, body)
    }

    /// Validates and prepares an `InlineComposer` submission:
    /// - If both title and body are empty, returns a validation error blocking submission.
    /// - If title is empty and body is non-empty, populates title with the first 14 chars of body.
    @MainActor
    public static func prepareSubmission(
        children: [FlatResolvedNode],
        formKey: FormDraftKey,
        draftStore: FormDraftStore,
        isEnglish: Bool = HolmKitL10n.isEnglish()
    ) -> [FieldError] {
        let (titleInfo, bodyInfo) = locateTitleAndBody(in: children)
        let titleText = titleInfo.flatMap { draftStore.value(for: formKey, field: $0.props.field)?.stringValue }?
            .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let bodyText = bodyInfo.flatMap { draftStore.value(for: formKey, field: $0.props.field)?.stringValue }?
            .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""

        if titleInfo != nil || bodyInfo != nil {
            if titleText.isEmpty && bodyText.isEmpty {
                let targetField = titleInfo?.props.field ?? bodyInfo?.props.field ?? "_form"
                let message = isEnglish
                    ? "Please write a title or some content before saving."
                    : "请先写一点标题或正文内容再保存。"
                return [FieldError(field: targetField, message: message)]
            }
            if titleText.isEmpty, !bodyText.isEmpty, let titleInfo {
                let derived = deriveAutoTitle(from: bodyText)
                if !derived.isEmpty {
                    draftStore.setValue(.text(derived), for: formKey, field: titleInfo.props.field, nodeId: titleInfo.nodeId)
                }
            }
        }
        return []
    }
}

/// Resolves validation errors returned by a form's `submit_action` so that errors targeting a different
/// sheet form's `field_id` (e.g., `um_ch_title` when `inline_chapter_composer` uses `um_ic_title`)
/// are mapped cleanly to the matching field or surfaced in the form-level error banner, never swallowed.
public enum HolmFormErrorResolver {
    public struct ResolvedErrors: Equatable, Sendable {
        public let byField: [String: String]
        public let bannerMessages: [String]

        public var combinedBannerText: String? {
            let trimmed = bannerMessages.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }
            return trimmed.isEmpty ? nil : trimmed.joined(separator: "\n")
        }
    }

    public static func resolve(
        rawErrors: [String: String],
        children: [FlatResolvedNode]
    ) -> ResolvedErrors {
        guard !rawErrors.isEmpty else {
            return ResolvedErrors(byField: [:], bannerMessages: [])
        }
        var visibleFields: [String] = []
        var nodeIdToField: [String: String] = [:]
        for child in children {
            if case let .fieldInput(props) = child.kind {
                visibleFields.append(props.field)
                nodeIdToField[child.irNodeId] = props.field
            }
        }
        let fieldSet = Set(visibleFields)

        var byField: [String: String] = [:]
        var bannerMessages: [String] = []

        for key in rawErrors.keys.sorted() {
            guard let message = rawErrors[key], !message.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                continue
            }
            if key == "_form" {
                bannerMessages.append(message)
                continue
            }
            if fieldSet.contains(key) {
                byField[key] = message
                continue
            }
            if let mappedField = nodeIdToField[key] {
                byField[mappedField] = message
                continue
            }
            // Suffix heuristic for reused sheet actions (e.g., `um_ch_title` -> `title`).
            let loweredKey = key.lowercased()
            let suffixMatches = visibleFields.filter { field in
                let loweredField = field.lowercased()
                return loweredKey == loweredField || loweredKey.hasSuffix("_\(loweredField)")
            }
            if suffixMatches.count == 1, let target = suffixMatches.first {
                byField[target] = message
            } else {
                bannerMessages.append(message)
            }
        }

        return ResolvedErrors(byField: byField, bannerMessages: bannerMessages)
    }
}

public enum HolmStarterPromptPolicy {
    public static let defaultPageSize = 3

    /// Starter prompts render ONLY when `starterPrompts` is non-empty AND the parent list has
    /// truly zero unfiltered records (`unfilteredTotalCount == 0`), never on a filtered empty state.
    public static func shouldShow(
        starterPrompts: [PromptStarterItem],
        parentUnfilteredTotalCount: UInt32?
    ) -> Bool {
        !starterPrompts.isEmpty && (parentUnfilteredTotalCount ?? 0) == 0
    }

    public static func pageCount(totalCount: Int, pageSize: Int = defaultPageSize) -> Int {
        guard totalCount > 0, pageSize > 0 else { return 0 }
        return (totalCount + pageSize - 1) / pageSize
    }

    public static func visibleSlice(
        from all: [PromptStarterItem],
        pageIndex: Int,
        pageSize: Int = defaultPageSize
    ) -> [PromptStarterItem] {
        guard !all.isEmpty, pageSize > 0 else { return [] }
        let pages = pageCount(totalCount: all.count, pageSize: pageSize)
        let normalizedPage = ((pageIndex % pages) + pages) % pages
        let start = normalizedPage * pageSize
        let end = min(start + pageSize, all.count)
        return Array(all[start..<end])
    }

    public static func nextPageIndex(
        current: Int,
        totalCount: Int,
        pageSize: Int = defaultPageSize
    ) -> Int {
        let pages = pageCount(totalCount: totalCount, pageSize: pageSize)
        guard pages > 1 else { return 0 }
        return (current + 1) % pages
    }
}

public enum HolmListReorderPolicy {
    /// Strict Item 99 A9 enablement gate:
    /// Enabled ONLY when `sortable == true`, `sortEntity`/`sortField` are non-empty,
    /// `reorderDisabledReason == nil`, no cross-filter or search query is active,
    /// not in preview/selection mode, and `rowRecordIds.count == renderedRowCount == unfilteredChildCount` (>= 2 rows).
    public static func canReorder(
        props: ListProps,
        renderedRowCount: Int,
        unfilteredChildCount: Int,
        blocksBusinessInteraction: Bool,
        hasActiveCrossFilter: Bool,
        hasActiveSearch: Bool
    ) -> Bool {
        guard props.sortable,
              !blocksBusinessInteraction,
              let entity = props.sortEntity, !entity.isEmpty,
              let sortField = props.sortField, !sortField.isEmpty,
              props.reorderDisabledReason == nil,
              !hasActiveCrossFilter,
              !hasActiveSearch,
              renderedRowCount >= 2,
              renderedRowCount == unfilteredChildCount,
              props.rowRecordIds.count == renderedRowCount
        else {
            return false
        }
        return true
    }

    /// Detects whether any search bar in the current arena (or standard search keys in `viewState`) has a non-empty query.
    public static func hasActiveSearch(arena: ResolvedArena, viewState: [String: HolmValue]) -> Bool {
        for node in arena.nodes {
            if case let .searchBar(searchProps) = node.kind {
                if !searchProps.currentValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    return true
                }
                if let val = viewState[searchProps.stateKey]?.stringValue,
                   !val.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    return true
                }
            }
        }
        for key in ["search", "query", "q"] {
            if let val = viewState[key]?.stringValue,
               !val.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                return true
            }
        }
        return false
    }

    /// Moves `sourceId` to the position currently occupied by `targetId`. Returns `nil` if no change.
    public static func moving(
        recordId sourceId: String,
        toPositionOf targetId: String,
        in currentOrder: [String]
    ) -> [String]? {
        guard sourceId != targetId,
              let fromIndex = currentOrder.firstIndex(of: sourceId),
              let toIndex = currentOrder.firstIndex(of: targetId)
        else {
            return nil
        }
        var updated = currentOrder
        let moved = updated.remove(at: fromIndex)
        updated.insert(moved, at: toIndex)
        return updated == currentOrder ? nil : updated
    }

    /// Moves the item at `index` by `delta` (`-1` up, `+1` down). Returns `nil` if out of bounds.
    public static func swapping(
        index: Int,
        delta: Int,
        in currentOrder: [String]
    ) -> [String]? {
        let targetIndex = index + delta
        guard currentOrder.indices.contains(index),
              currentOrder.indices.contains(targetIndex),
              index != targetIndex
        else {
            return nil
        }
        var updated = currentOrder
        updated.swapAt(index, targetIndex)
        return updated
    }
}

// MARK: - Wrapping Flow Layout (for 4–7 Enum Pill Chips)

/// Lightweight native SwiftUI `Layout` arranging pill chips horizontally with automatic line wrapping.
public struct HolmWrappingFlowLayout: Layout {
    public var horizontalSpacing: CGFloat
    public var verticalSpacing: CGFloat

    public init(horizontalSpacing: CGFloat = 6, verticalSpacing: CGFloat = 6) {
        self.horizontalSpacing = horizontalSpacing
        self.verticalSpacing = verticalSpacing
    }

    public func sizeThatFits(
        proposal: ProposedViewSize,
        subviews: Subviews,
        cache: inout ()
    ) -> CGSize {
        let maxWidth = proposal.width ?? .infinity
        var currentX: CGFloat = 0
        var currentY: CGFloat = 0
        var rowHeight: CGFloat = 0
        var usedWidth: CGFloat = 0

        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if currentX > 0 && currentX + size.width > maxWidth {
                currentX = 0
                currentY += rowHeight + verticalSpacing
                rowHeight = 0
            }
            usedWidth = max(usedWidth, currentX + size.width)
            currentX += size.width + horizontalSpacing
            rowHeight = max(rowHeight, size.height)
        }
        return CGSize(
            width: maxWidth.isFinite ? maxWidth : usedWidth,
            height: currentY + rowHeight
        )
    }

    public func placeSubviews(
        in bounds: CGRect,
        proposal: ProposedViewSize,
        subviews: Subviews,
        cache: inout ()
    ) {
        var currentX = bounds.minX
        var currentY = bounds.minY
        var rowHeight: CGFloat = 0

        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if currentX > bounds.minX && currentX + size.width > bounds.maxX {
                currentX = bounds.minX
                currentY += rowHeight + verticalSpacing
                rowHeight = 0
            }
            subview.place(
                at: CGPoint(x: currentX, y: currentY),
                proposal: ProposedViewSize(width: size.width, height: size.height)
            )
            currentX += size.width + horizontalSpacing
            rowHeight = max(rowHeight, size.height)
        }
    }
}

// MARK: - Visual QA Components (Pure SwiftUI Drag Handle, NaturalDraft Copy, Flat Capsule Button)

/// Pure SwiftUI 2×3 6-dot sortable drag grip handle (zero SF Symbol version risk across macOS/iOS).
public struct HolmDragHandleIcon: View {
    public let isHovered: Bool

    public init(isHovered: Bool = false) {
        self.isHovered = isHovered
    }

    public var body: some View {
        VStack(spacing: 2.5) {
            ForEach(0..<3, id: \.self) { _ in
                HStack(spacing: 2.5) {
                    Circle()
                        .frame(width: 2.5, height: 2.5)
                    Circle()
                        .frame(width: 2.5, height: 2.5)
                }
            }
        }
        .foregroundStyle(Color.secondary.opacity(isHovered ? 0.95 : 0.65))
        .frame(width: 18, height: 28)
        .contentShape(Rectangle())
        .accessibilityHidden(true)
    }
}

/// Concise default placeholders for `NaturalDraftCard` so narrow desktop rails never clip.
public enum HolmNaturalDraftCopy {
    public static func defaultPlaceholder(isEnglish: Bool) -> String {
        isEnglish ? "Type a quick note…" : "一句话快记，回车解析…"
    }
}

/// Pure SwiftUI flat capsule button style avoiding macOS default AppKit `NSButton` bezel artifacts.
struct HolmFlatCapsuleButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .clipShape(Capsule())
            .contentShape(Capsule())
            .opacity(configuration.isPressed ? 0.78 : 1.0)
    }
}
