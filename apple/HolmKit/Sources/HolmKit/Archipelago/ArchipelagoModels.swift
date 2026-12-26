import Foundation

/// Capability that a source island may explicitly request on a target island.
public enum CrossIslandCapability: String, Sendable, Equatable, Hashable, Codable, CaseIterable {
    case writeRecord = "write_record"
    case dispatchAction = "dispatch_action"

    public func localizedTitle(isEnglish: Bool = HolmKitL10n.isEnglish()) -> String {
        switch self {
        case .writeRecord:
            return isEnglish ? "Write Record" : "写入记录"
        case .dispatchAction:
            return isEnglish ? "Dispatch Action" : "触发动作"
        }
    }

    public func localizedSummary(isEnglish: Bool = HolmKitL10n.isEnglish()) -> String {
        switch self {
        case .writeRecord:
            return isEnglish
                ? "Allows inserting validated records into the target island."
                : "允许向目标小岛写入通过校验的记录。"
        case .dispatchAction:
            return isEnglish
                ? "Allows triggering one action in the target island (depth limited to 1)."
                : "允许触发目标小岛的一个动作（跨岛深度上限为 1，防递归循环）。"
        }
    }

    public var systemImage: String {
        switch self {
        case .writeRecord:
            return "square.and.pencil"
        case .dispatchAction:
            return "arrow.turn.down.right"
        }
    }
}

/// Kind of cross-island link recognized from an island's current head IR.
///
/// Read-only queries and navigation need no local grant; write kinds map to the
/// existing [`CrossIslandCapability`] deny-by-default permissions.
public enum CrossIslandLinkKind: String, Sendable, Equatable, Hashable, Codable, CaseIterable {
    case readQuery = "read_query"
    case navigate = "navigate"
    case writeRecord = "write_record"
    case dispatchAction = "dispatch_action"

    public var requiresGrant: Bool {
        switch self {
        case .readQuery, .navigate:
            return false
        case .writeRecord, .dispatchAction:
            return true
        }
    }

    public var capability: CrossIslandCapability? {
        switch self {
        case .readQuery, .navigate:
            return nil
        case .writeRecord:
            return .writeRecord
        case .dispatchAction:
            return .dispatchAction
        }
    }

    /// Stable machine-readable permission key used by the management UI/tests.
    public var permissionKey: String {
        capability?.rawValue ?? "none"
    }

    public func localizedTitle(isEnglish: Bool = HolmKitL10n.isEnglish()) -> String {
        switch self {
        case .readQuery:
            return isEnglish ? "Read-only query" : "只读查询"
        case .navigate:
            return isEnglish ? "Navigation link" : "页面跳转"
        case .writeRecord:
            return isEnglish ? "Write record" : "写入记录"
        case .dispatchAction:
            return isEnglish ? "Trigger action" : "触发动作"
        }
    }

    public func localizedSummary(isEnglish: Bool = HolmKitL10n.isEnglish()) -> String {
        switch self {
        case .readQuery:
            return isEnglish
                ? "Reads structured data from another island. No permission needed."
                : "读取另一座小岛的结构化数据，无需授权。"
        case .navigate:
            return isEnglish
                ? "Opens another island's view. No permission needed."
                : "跳转到另一座小岛的页面，无需授权。"
        case .writeRecord:
            return isEnglish
                ? "Inserts validated records into another island. Requires a local write permission."
                : "向另一座小岛写入通过校验的记录，需要本机写入授权。"
        case .dispatchAction:
            return isEnglish
                ? "Triggers an action on another island. Requires a local action permission."
                : "触发另一座小岛的动作，需要本机动作授权。"
        }
    }

    public var systemImage: String {
        switch self {
        case .readQuery:
            return "doc.text.magnifyingglass"
        case .navigate:
            return "arrow.right.circle"
        case .writeRecord:
            return "square.and.pencil"
        case .dispatchAction:
            return "bolt.turn.right"
        }
    }
}

/// A privacy-safe, aggregated cross-island link detected in the current version of an island.
///
/// One record per `(sourceIslandId, targetIslandId, kind)` bucket. `targetSubjects`
/// contains deduped entity/action IDs and `referenceCount` is the raw occurrence count.
public struct CrossIslandLinkRecord: Identifiable, Sendable, Equatable, Hashable, Codable {
    public let sourceIslandId: String
    public let targetIslandId: String
    public let kind: CrossIslandLinkKind
    public let targetSubjects: [String]
    public let referenceCount: Int

    public var id: String {
        "\(sourceIslandId)->\(targetIslandId):\(kind.rawValue)"
    }

    public var requiresGrant: Bool { kind.requiresGrant }
    public var capability: CrossIslandCapability? { kind.capability }
    public var permissionKey: String { kind.permissionKey }

    public init(
        sourceIslandId: String,
        targetIslandId: String,
        kind: CrossIslandLinkKind,
        targetSubjects: [String] = [],
        referenceCount: Int = 1
    ) {
        self.sourceIslandId = sourceIslandId
        self.targetIslandId = targetIslandId
        self.kind = kind
        self.targetSubjects = targetSubjects
        self.referenceCount = referenceCount
    }
}

/// Persisted local-only grant entry matching `cross_island_grants` in SQLite v4.
public struct CrossIslandGrantRecord: Identifiable, Sendable, Equatable, Hashable, Codable {
    public let sourceIslandId: String
    public let targetIslandId: String
    public let capability: CrossIslandCapability
    public let grantedAtMs: Int64
    public let revokedAtMs: Int64?
    public let note: String?

    public var id: String {
        "\(sourceIslandId)->\(targetIslandId):\(capability.rawValue)"
    }

    public var isActive: Bool {
        revokedAtMs == nil
    }

    public init(
        sourceIslandId: String,
        targetIslandId: String,
        capability: CrossIslandCapability,
        grantedAtMs: Int64,
        revokedAtMs: Int64? = nil,
        note: String? = nil
    ) {
        self.sourceIslandId = sourceIslandId
        self.targetIslandId = targetIslandId
        self.capability = capability
        self.grantedAtMs = grantedAtMs
        self.revokedAtMs = revokedAtMs
        self.note = note
    }
}

/// Structured authorization request surfaced to the user when a cross-island write is blocked by deny-by-default.
public struct CrossIslandGrantRequest: Identifiable, Sendable, Equatable, Hashable, Codable {
    public let sourceIslandId: String
    public let sourceIslandName: String
    public let targetIslandId: String
    public let targetIslandName: String
    public let capability: CrossIslandCapability
    public let targetEntityOrAction: String?
    public let fieldNames: [String]
    public let message: String
    public let showSyncVersionNotice: Bool

    public var id: String {
        "\(sourceIslandId)->\(targetIslandId):\(capability.rawValue):\(targetEntityOrAction ?? "")"
    }

    public init(
        sourceIslandId: String,
        sourceIslandName: String,
        targetIslandId: String,
        targetIslandName: String,
        capability: CrossIslandCapability,
        targetEntityOrAction: String? = nil,
        fieldNames: [String] = [],
        message: String,
        showSyncVersionNotice: Bool = true
    ) {
        self.sourceIslandId = sourceIslandId
        self.sourceIslandName = sourceIslandName
        self.targetIslandId = targetIslandId
        self.targetIslandName = targetIslandName
        self.capability = capability
        self.targetEntityOrAction = targetEntityOrAction
        self.fieldNames = fieldNames
        self.message = message
        self.showSyncVersionNotice = showSyncVersionNotice
    }
}

/// Deep-link navigation instruction emitted by `ActionStep::NavigateIsland`.
public struct CrossIslandNavigationTarget: Sendable, Equatable, Hashable, Codable {
    public let targetIslandId: String
    public let viewId: String?
    public let params: [String: HolmValue]

    public init(targetIslandId: String, viewId: String? = nil, params: [String: HolmValue] = [:]) {
        self.targetIslandId = targetIslandId
        self.viewId = viewId
        self.params = params
    }
}

/// Standardized placeholder codes emitted by `holm-runtime/src/arena.rs` when a cross-island read query degrades.
public enum CrossIslandDegradationCode {
    public static let prefix = "cross_island_"
    public static let targetMissing = "cross_island_target_missing"
    public static let entityMissing = "cross_island_entity_missing"
    public static let fieldMissing = "cross_island_field_missing"
    public static let schemaIncompatible = "cross_island_schema_incompatible"

    public static func isCrossIslandDegradation(_ code: String) -> Bool {
        code.hasPrefix(prefix)
    }

    public static func localizedTitle(for code: String, isEnglish: Bool = HolmKitL10n.isEnglish()) -> String {
        switch code {
        case targetMissing:
            return isEnglish ? "Source Island Unavailable" : "源小岛已移除或不可用"
        case entityMissing:
            return isEnglish ? "Source Entity Changed" : "源小岛实体已移除"
        case fieldMissing:
            return isEnglish ? "Source Field Changed" : "源小岛字段已变更"
        case schemaIncompatible:
            return isEnglish ? "Cross-Island Schema Mismatch" : "跨岛数据结构不兼容"
        default:
            return isEnglish ? "Cross-Island Link Degraded" : "跨岛联动已降级"
        }
    }

    public static func localizedSubtitle(isEnglish: Bool = HolmKitL10n.isEnglish()) -> String {
        isEnglish
            ? "This island keeps working normally. Rebind this reference in Shaper."
            : "当前小岛仍可正常使用，点击下方可在 Shaper 中重新绑定。"
    }
}

/// Minimal dependency-injection protocol so Integrator can wire `LiveHolmEngineClient` without modifying WS-B views.
public protocol CrossIslandGrantManaging: Sendable {
    func listCrossIslandGrants(sourceIslandId: String?) async throws -> [CrossIslandGrantRecord]
    func setCrossIslandGrant(
        sourceIslandId: String,
        targetIslandId: String,
        capability: CrossIslandCapability,
        enabled: Bool,
        note: String?
    ) async throws
}
