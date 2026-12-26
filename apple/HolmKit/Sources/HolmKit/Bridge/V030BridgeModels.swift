import Foundation

// MARK: - Archipelago (WS-B) Bridge Models

/// Flat Swift representation of `FfiCrossIslandStepStatus`.
public enum CrossIslandStepStatus: Sendable, Equatable, Codable {
    case succeeded(insertedRecordId: String?)
    case dryRunValidated
    case grantRequired(
        capability: CrossIslandCapability,
        fieldNames: [String],
        actionId: String?,
        message: String
    )
    case depthLimitExceeded(depth: UInt8, maxDepth: UInt8, message: String)
    case targetIslandMissing(message: String)
    case targetMissing(message: String)
    case targetSchemaIncompatible(message: String)
    case invalidTarget(message: String)
    case targetExecutionFailed(message: String)
}

/// Flat Swift representation of `FfiCrossIslandStepOutcome`.
public struct CrossIslandStepOutcome: Sendable, Equatable, Codable {
    public let op: String
    public let targetIslandId: String
    public let targetEntityOrAction: String?
    public let status: CrossIslandStepStatus

    public init(
        op: String,
        targetIslandId: String,
        targetEntityOrAction: String? = nil,
        status: CrossIslandStepStatus
    ) {
        self.op = op
        self.targetIslandId = targetIslandId
        self.targetEntityOrAction = targetEntityOrAction
        self.status = status
    }
}

/// Privacy-safe field schema summary for cross-island authorization/binding UIs.
public struct CrossIslandFieldSummary: Sendable, Equatable, Codable {
    public let name: String
    public let fieldType: String
    public let required: Bool
    public let hasDefault: Bool
    public let enumValues: [String]?

    public init(
        name: String,
        fieldType: String,
        required: Bool,
        hasDefault: Bool,
        enumValues: [String]? = nil
    ) {
        self.name = name
        self.fieldType = fieldType
        self.required = required
        self.hasDefault = hasDefault
        self.enumValues = enumValues
    }
}

/// Entity schema summary for a target island.
public struct EntitySchemaBrief: Sendable, Equatable, Codable {
    public let entityId: String
    public let fields: [CrossIslandFieldSummary]

    public init(entityId: String, fields: [CrossIslandFieldSummary]) {
        self.entityId = entityId
        self.fields = fields
    }
}

/// Privacy-safe schema summary of an island (zero user records read).
public struct IslandSchemaBrief: Sendable, Equatable, Codable {
    public let islandId: String
    public let name: String
    public let entities: [EntitySchemaBrief]
    public let actionIds: [String]
    public let viewIds: [String]
    /// Cross-island links recognized from this island's current head IR.
    public let crossIslandLinks: [CrossIslandLinkRecord]

    public init(
        islandId: String,
        name: String,
        entities: [EntitySchemaBrief] = [],
        actionIds: [String] = [],
        viewIds: [String] = [],
        crossIslandLinks: [CrossIslandLinkRecord] = []
    ) {
        self.islandId = islandId
        self.name = name
        self.entities = entities
        self.actionIds = actionIds
        self.viewIds = viewIds
        self.crossIslandLinks = crossIslandLinks
    }

    /// Older cached briefs predate `crossIslandLinks`; decode it as empty rather
    /// than failing the whole brief.
    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        islandId = try container.decode(String.self, forKey: .islandId)
        name = try container.decode(String.self, forKey: .name)
        entities = try container.decodeIfPresent([EntitySchemaBrief].self, forKey: .entities) ?? []
        actionIds = try container.decodeIfPresent([String].self, forKey: .actionIds) ?? []
        viewIds = try container.decodeIfPresent([String].self, forKey: .viewIds) ?? []
        crossIslandLinks = try container.decodeIfPresent([CrossIslandLinkRecord].self, forKey: .crossIslandLinks) ?? []
    }
}

// MARK: - Blueprint (WS-E) Bridge Models

/// Curated gallery template entry from Rust Core.
public struct GalleryTemplateInfo: Identifiable, Sendable, Equatable, Codable {
    public var id: String { slug }
    public let slug: String
    public let style: String
    public let accent: String
    public let zhName: String
    public let enName: String

    public init(slug: String, style: String, accent: String, zhName: String, enName: String) {
        self.slug = slug
        self.style = style
        self.accent = accent
        self.zhName = zhName
        self.enName = enName
    }
}

/// Encoded three-tier adaptive blueprint bundle from Rust Core.
public struct EncodedBlueprintBundle: Sendable, Equatable, Codable {
    public let tier: BlueprintTier
    public let islandId: String
    public let islandName: String
    public let themeStyle: BlueprintThemeStyle
    public let accent: String
    public let qrPayload: String?
    public let clipboardPayload: String
    public let uriByteLen: UInt64
    public let compressedByteLen: UInt64
    public let uncompressedByteLen: UInt64
    public let redactedStrings: UInt32
    public let strippedCrossIslandWrites: UInt32

    public init(
        tier: BlueprintTier,
        islandId: String,
        islandName: String,
        themeStyle: BlueprintThemeStyle,
        accent: String,
        qrPayload: String?,
        clipboardPayload: String,
        uriByteLen: UInt64,
        compressedByteLen: UInt64,
        uncompressedByteLen: UInt64,
        redactedStrings: UInt32 = 0,
        strippedCrossIslandWrites: UInt32 = 0
    ) {
        self.tier = tier
        self.islandId = islandId
        self.islandName = islandName
        self.themeStyle = themeStyle
        self.accent = accent
        self.qrPayload = qrPayload
        self.clipboardPayload = clipboardPayload
        self.uriByteLen = uriByteLen
        self.compressedByteLen = compressedByteLen
        self.uncompressedByteLen = uncompressedByteLen
        self.redactedStrings = redactedStrings
        self.strippedCrossIslandWrites = strippedCrossIslandWrites
    }

    public func makeCardData(
        subtitle: String = "",
        entityCount: Int = 0,
        viewCount: Int = 0,
        reminderCount: Int = 0
    ) -> BlueprintCardData {
        BlueprintCardData(
            tier: tier,
            islandId: islandId,
            islandName: islandName,
            subtitle: subtitle,
            themeStyle: themeStyle,
            accentName: accent,
            qrPayload: qrPayload,
            clipboardPayload: clipboardPayload,
            uriByteLen: Int(uriByteLen),
            entityCount: entityCount,
            viewCount: viewCount,
            reminderCount: reminderCount
        )
    }
}

/// Validation preview for an external blueprint payload before commit.
public struct BlueprintImportPreviewResult: Sendable, Equatable {
    public let info: BlueprintClonePreviewInfo
    public let hasCrossIslandRefs: Bool
    public let referencedIslandIds: [String]
    public let diagnostics: [DiagnosticError]

    public var isValid: Bool {
        diagnostics.isEmpty
    }

    public init(
        info: BlueprintClonePreviewInfo,
        hasCrossIslandRefs: Bool = false,
        referencedIslandIds: [String] = [],
        diagnostics: [DiagnosticError] = []
    ) {
        self.info = info
        self.hasCrossIslandRefs = hasCrossIslandRefs
        self.referencedIslandIds = referencedIslandIds
        self.diagnostics = diagnostics
    }
}
