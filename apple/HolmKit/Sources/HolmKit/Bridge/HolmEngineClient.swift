import Foundation

/// Errors raised by `HolmEngineClient` implementations or `HolmEngineService`.
public enum HolmEngineError: Error, LocalizedError, Sendable, Equatable {
    case islandNotFound(String)
    case viewNotFound(String)
    case actionNotFound(String)
    case revisionNotFound(String)
    case shapeSessionNotFound(String)
    case invalidInput(String)
    case coreFailure(String)

    public var errorDescription: String? {
        switch self {
        case let .islandNotFound(id):
            return "未找到小岛：\(id)"
        case let .viewNotFound(id):
            return "未找到视图：\(id)"
        case let .actionNotFound(id):
            return "未找到动作：\(id)"
        case let .revisionNotFound(id):
            return "未找到历史版本：\(id)"
        case let .shapeSessionNotFound(id):
            return "Shaper 会话已过期或不存在：\(id)"
        case let .invalidInput(detail):
            return "输入参数无效：\(detail)"
        case let .coreFailure(detail):
            return "内核执行失败：\(detail)"
        }
    }
}

/// FFI-aligned engine abstraction allowing seamless swap between `PreviewMockEngineClient`
/// and the UniFFI `HolmCore.xcframework` adapter during integration.
public protocol HolmEngineClient: Sendable {
    func listIslands() async throws -> [IslandSummary]

    func loadIslandSnapshot(
        islandId: String,
        viewId: String,
        params: [String: HolmValue],
        viewState: [String: HolmValue],
        snapshotSeq: UInt64,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> ResolvedArena

    func executeAction(
        islandId: String,
        actionId: String,
        args: [String: HolmValue],
        formDraft: [String: HolmValue],
        viewId: String,
        params: [String: HolmValue],
        viewState: [String: HolmValue],
        snapshotSeq: UInt64,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> ActionOutcome

    func getActionConfirm(islandId: String, actionId: String) async throws -> ConfirmSpec?

    func loadMenuBarSnapshot(
        islandId: String,
        viewState: [String: HolmValue],
        snapshotSeq: UInt64,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> MenuBarSnapshot

    func beginShape(
        islandId: String?,
        targetIrNodeId: String?,
        userInstruction: String
    ) async throws -> ShapeStep

    func refineShape(
        sessionId: String,
        followUpInstruction: String,
        targetIrNodeId: String?
    ) async throws -> ShapeStep

    func stepShape(
        sessionId: String,
        rawLlmOutput: String
    ) async throws -> ShapeStep

    func commitShape(sessionId: String) async throws -> RevisionInfo

    func discardShape(sessionId: String) async throws

    func cancelRefine(sessionId: String) async throws

    func listRevisions(islandId: String) async throws -> [RevisionInfo]

    func rollbackToRevision(islandId: String, revId: String) async throws -> RevisionInfo

    func exportIslandJson(islandId: String) async throws -> String
}

public extension HolmEngineClient {
    func getActionConfirm(islandId: String, actionId: String) async throws -> ConfirmSpec? {
        nil
    }

    func loadMenuBarSnapshot(
        islandId: String,
        viewState: [String: HolmValue],
        snapshotSeq: UInt64,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> MenuBarSnapshot {
        let islands = try await listIslands()
        let summary = islands.first { $0.islandId == islandId }
        let arena = try await loadIslandSnapshot(
            islandId: islandId,
            viewId: "home",
            params: [:],
            viewState: viewState,
            snapshotSeq: snapshotSeq,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
        let firstMetric = arena.nodes.compactMap { node -> String? in
            if case let .metricCard(props) = node.kind {
                return props.value
            }
            return nil
        }.first
        let rawPill = firstMetric ?? summary?.name ?? islandId
        let compactPill = rawPill.replacingOccurrences(of: " ", with: "")
        let truncatedPill = compactPill.count > 18 ? String(compactPill.prefix(18)) : compactPill
        return MenuBarSnapshot(
            islandId: islandId,
            islandName: summary?.name ?? islandId,
            accent: summary?.accent ?? "accent",
            sfSymbol: IconRegistry.symbolName(for: summary?.icon),
            pillIcon: nil,
            pillText: truncatedPill,
            arena: arena
        )
    }

    func refineShape(
        sessionId: String,
        followUpInstruction: String,
        targetIrNodeId: String?
    ) async throws -> ShapeStep {
        throw HolmEngineError.coreFailure("当前引擎暂不支持多轮追问")
    }

    func cancelRefine(sessionId: String) async throws {
        // Default no-op preserves existing pending preview when a client lacks refine support.
    }
}

/// Actor wrapper around `HolmEngineClient` guaranteeing serialized request sequence allocation
/// prior to `await` so late responses never overtake newer requests across the bridge boundary.
public actor HolmEngineService {
    private let client: any HolmEngineClient
    private var nextRequestSeq: UInt64 = 1

    public init(client: any HolmEngineClient) {
        self.client = client
    }

    public func listIslands() async throws -> [IslandSummary] {
        try await client.listIslands()
    }

    public func loadIslandSnapshot(
        islandId: String,
        viewId: String,
        params: [String: HolmValue] = [:],
        viewState: [String: HolmValue] = [:],
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> ResolvedArena {
        let requestSeq = allocateRequestSeq()
        return try await client.loadIslandSnapshot(
            islandId: islandId,
            viewId: viewId,
            params: params,
            viewState: viewState,
            snapshotSeq: requestSeq,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func executeAction(
        islandId: String,
        actionId: String,
        args: [String: HolmValue] = [:],
        formDraft: [String: HolmValue] = [:],
        viewId: String,
        params: [String: HolmValue] = [:],
        viewState: [String: HolmValue] = [:],
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> ActionOutcome {
        let requestSeq = allocateRequestSeq()
        return try await client.executeAction(
            islandId: islandId,
            actionId: actionId,
            args: args,
            formDraft: formDraft,
            viewId: viewId,
            params: params,
            viewState: viewState,
            snapshotSeq: requestSeq,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func getActionConfirm(islandId: String, actionId: String) async throws -> ConfirmSpec? {
        try await client.getActionConfirm(islandId: islandId, actionId: actionId)
    }

    public func loadMenuBarSnapshot(
        islandId: String,
        viewState: [String: HolmValue] = [:],
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> MenuBarSnapshot {
        let requestSeq = allocateRequestSeq()
        return try await client.loadMenuBarSnapshot(
            islandId: islandId,
            viewState: viewState,
            snapshotSeq: requestSeq,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func beginShape(
        islandId: String?,
        targetIrNodeId: String?,
        userInstruction: String
    ) async throws -> ShapeStep {
        try await client.beginShape(
            islandId: islandId,
            targetIrNodeId: targetIrNodeId,
            userInstruction: userInstruction
        )
    }

    public func refineShape(
        sessionId: String,
        followUpInstruction: String,
        targetIrNodeId: String?
    ) async throws -> ShapeStep {
        try await client.refineShape(
            sessionId: sessionId,
            followUpInstruction: followUpInstruction,
            targetIrNodeId: targetIrNodeId
        )
    }

    public func stepShape(
        sessionId: String,
        rawLlmOutput: String
    ) async throws -> ShapeStep {
        try await client.stepShape(sessionId: sessionId, rawLlmOutput: rawLlmOutput)
    }

    public func commitShape(sessionId: String) async throws -> RevisionInfo {
        try await client.commitShape(sessionId: sessionId)
    }

    public func discardShape(sessionId: String) async throws {
        try await client.discardShape(sessionId: sessionId)
    }

    public func cancelRefine(sessionId: String) async throws {
        try await client.cancelRefine(sessionId: sessionId)
    }

    public func listRevisions(islandId: String) async throws -> [RevisionInfo] {
        try await client.listRevisions(islandId: islandId)
    }

    public func rollbackToRevision(islandId: String, revId: String) async throws -> RevisionInfo {
        try await client.rollbackToRevision(islandId: islandId, revId: revId)
    }

    public func exportIslandJson(islandId: String) async throws -> String {
        try await client.exportIslandJson(islandId: islandId)
    }

    private func allocateRequestSeq() -> UInt64 {
        let seq = nextRequestSeq
        nextRequestSeq += 1
        return seq
    }
}
