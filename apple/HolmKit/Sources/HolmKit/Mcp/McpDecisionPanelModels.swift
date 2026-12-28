import Foundation

/// Semantic visual tone for structured summary items inside an MCP decision panel.
public enum McpPanelTone: String, Sendable, Equatable, Codable, Hashable {
    case neutral
    case positive
    case warning
    case destructive
}

/// Supported input field kinds in the canonical MCP decision panel payload.
public enum McpPanelFieldType: String, Sendable, Equatable, Codable, Hashable {
    case text
    case multiline
    case number
    case bool
    case `enum`
}

/// Action button visual priority in the decision panel footer.
public enum McpPanelActionStyle: String, Sendable, Equatable, Codable, Hashable {
    case primary
    case secondary
    case destructive
}

/// Typed JSON value used for `default_value` and submitted `values` map entries.
public enum McpPanelFieldValue: Sendable, Equatable, Hashable, Codable {
    case string(String)
    case number(Double)
    case bool(Bool)
    case null

    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        if container.decodeNil() {
            self = .null
        } else if let b = try? container.decode(Bool.self) {
            self = .bool(b)
        } else if let n = try? container.decode(Double.self) {
            self = .number(n)
        } else if let s = try? container.decode(String.self) {
            self = .string(s)
        } else {
            self = .null
        }
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        switch self {
        case let .string(s):
            try container.encode(s)
        case let .number(n):
            if n.isFinite, n.rounded() == n, n >= Double(Int64.min), n <= Double(Int64.max) {
                try container.encode(Int64(n))
            } else {
                try container.encode(n)
            }
        case let .bool(b):
            try container.encode(b)
        case .null:
            try container.encodeNil()
        }
    }

    public var stringDisplay: String {
        switch self {
        case let .string(s):
            return s
        case let .number(n):
            if n.isFinite, n.rounded() == n {
                return String(Int64(n))
            }
            return String(n)
        case let .bool(b):
            return b ? "true" : "false"
        case .null:
            return ""
        }
    }

    public var boolValue: Bool {
        switch self {
        case let .bool(b):
            return b
        case let .number(n):
            return n != 0
        case let .string(s):
            return ["true", "1", "yes"].contains(s.trimmingCharacters(in: .whitespacesAndNewlines).lowercased())
        case .null:
            return false
        }
    }
}

public struct McpPanelSectionItem: Sendable, Equatable, Hashable, Codable, Identifiable {
    public var id: String { "\(label)::\(value)" }
    public let label: String
    public let value: String
    public let tone: McpPanelTone

    public init(label: String, value: String, tone: McpPanelTone = .neutral) {
        self.label = label
        self.value = value
        self.tone = tone
    }

    private enum CodingKeys: String, CodingKey {
        case label
        case value
        case tone
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        label = (try? c.decode(String.self, forKey: .label)) ?? ""
        value = (try? c.decode(String.self, forKey: .value)) ?? ""
        let toneRaw = (try? c.decode(String.self, forKey: .tone)) ?? "neutral"
        tone = McpPanelTone(rawValue: toneRaw) ?? .neutral
    }
}

public struct McpPanelCodeDiffSpec: Sendable, Equatable, Hashable, Codable {
    public let filePath: String?
    public let language: String?
    public let diffText: String?
    public let beforeText: String?
    public let afterText: String?

    public init(
        filePath: String? = nil,
        language: String? = nil,
        diffText: String? = nil,
        beforeText: String? = nil,
        afterText: String? = nil
    ) {
        self.filePath = filePath
        self.language = language
        self.diffText = diffText
        self.beforeText = beforeText
        self.afterText = afterText
    }

    private enum CodingKeys: String, CodingKey {
        case filePath = "file_path"
        case language
        case diffText = "diff_text"
        case beforeText = "before_text"
        case afterText = "after_text"
    }
}

public struct McpPanelLogEntry: Sendable, Equatable, Hashable, Codable {
    public let timestamp: String?
    public let level: String?
    public let group: String?
    public let message: String
    public let detail: String?

    public init(
        timestamp: String? = nil,
        level: String? = nil,
        group: String? = nil,
        message: String,
        detail: String? = nil
    ) {
        self.timestamp = timestamp
        self.level = level
        self.group = group
        self.message = message
        self.detail = detail
    }
}

public struct McpPanelLogStreamSpec: Sendable, Equatable, Hashable, Codable {
    public let entries: [McpPanelLogEntry]
    public let rawLog: String?
    public let defaultCollapsed: Bool?

    public init(
        entries: [McpPanelLogEntry] = [],
        rawLog: String? = nil,
        defaultCollapsed: Bool? = nil
    ) {
        self.entries = entries
        self.rawLog = rawLog
        self.defaultCollapsed = defaultCollapsed
    }

    private enum CodingKeys: String, CodingKey {
        case entries
        case rawLog = "raw_log"
        case defaultCollapsed = "default_collapsed"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        entries = (try? c.decode([McpPanelLogEntry].self, forKey: .entries)) ?? []
        rawLog = try? c.decodeIfPresent(String.self, forKey: .rawLog)
        defaultCollapsed = try? c.decodeIfPresent(Bool.self, forKey: .defaultCollapsed)
    }
}

public struct McpPanelJsonTreeSpec: Sendable, Equatable, Hashable, Codable {
    public let jsonText: String
    public let initialExpandDepth: UInt32?

    public init(jsonText: String, initialExpandDepth: UInt32? = nil) {
        self.jsonText = jsonText
        self.initialExpandDepth = initialExpandDepth
    }

    private enum CodingKeys: String, CodingKey {
        case jsonText = "json_text"
        case initialExpandDepth = "initial_expand_depth"
    }
}

public struct McpPanelAnnotation: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let id: String
    public let sectionId: String
    public let targetType: String
    public let targetId: String
    public let x: Double?
    public let y: Double?
    public let note: String

    public init(
        sectionId: String,
        targetType: String,
        targetId: String,
        x: Double? = nil,
        y: Double? = nil,
        note: String,
        id: String = UUID().uuidString
    ) {
        self.id = id
        self.sectionId = sectionId
        self.targetType = targetType
        self.targetId = targetId
        self.x = x
        self.y = y
        self.note = String(note.prefix(300))
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = UUID().uuidString
        sectionId = try c.decode(String.self, forKey: .sectionId)
        targetType = try c.decode(String.self, forKey: .targetType)
        targetId = try c.decode(String.self, forKey: .targetId)
        x = try c.decodeIfPresent(Double.self, forKey: .x)
        y = try c.decodeIfPresent(Double.self, forKey: .y)
        note = String((try c.decode(String.self, forKey: .note)).prefix(300))
    }

    public static func == (lhs: McpPanelAnnotation, rhs: McpPanelAnnotation) -> Bool {
        lhs.sectionId == rhs.sectionId
            && lhs.targetType == rhs.targetType
            && lhs.targetId == rhs.targetId
            && lhs.x == rhs.x
            && lhs.y == rhs.y
            && lhs.note == rhs.note
    }

    public func hash(into hasher: inout Hasher) {
        hasher.combine(sectionId)
        hasher.combine(targetType)
        hasher.combine(targetId)
        hasher.combine(x)
        hasher.combine(y)
        hasher.combine(note)
    }

    private enum CodingKeys: String, CodingKey {
        case sectionId = "section_id"
        case targetType = "target_type"
        case targetId = "target_id"
        case x, y, note
    }
}

public struct McpPanelArtifactCanvasSpec: Sendable, Equatable, Hashable, Codable {
    public let mode: String?
    public let items: [ArtifactCanvasItem]
    public let checks: [ArtifactCheckItem]
    public let allowPinAnnotations: Bool?

    public init(
        mode: String? = "single",
        items: [ArtifactCanvasItem] = [],
        checks: [ArtifactCheckItem] = [],
        allowPinAnnotations: Bool? = true
    ) {
        self.mode = mode
        self.items = items
        self.checks = checks
        self.allowPinAnnotations = allowPinAnnotations
    }

    private enum CodingKeys: String, CodingKey {
        case mode, items, checks
        case allowPinAnnotations = "allow_pin_annotations"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        mode = try? c.decodeIfPresent(String.self, forKey: .mode)
        items = (try? c.decodeIfPresent([ArtifactCanvasItem].self, forKey: .items)) ?? []
        checks = (try? c.decodeIfPresent([ArtifactCheckItem].self, forKey: .checks)) ?? []
        allowPinAnnotations = try? c.decodeIfPresent(Bool.self, forKey: .allowPinAnnotations)
    }
}

public struct McpPanelNodeGraphSpec: Sendable, Equatable, Hashable, Codable {
    public let layout: String?
    public let direction: String?
    public let nodes: [NodeGraphNode]
    public let edges: [NodeGraphEdge]
    public let selectable: Bool?

    public init(
        layout: String? = "dag",
        direction: String? = "lr",
        nodes: [NodeGraphNode] = [],
        edges: [NodeGraphEdge] = [],
        selectable: Bool? = false
    ) {
        self.layout = layout
        self.direction = direction
        self.nodes = nodes
        self.edges = edges
        self.selectable = selectable
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        layout = try? c.decodeIfPresent(String.self, forKey: .layout)
        direction = try? c.decodeIfPresent(String.self, forKey: .direction)
        nodes = (try? c.decodeIfPresent([NodeGraphNode].self, forKey: .nodes)) ?? []
        edges = (try? c.decodeIfPresent([NodeGraphEdge].self, forKey: .edges)) ?? []
        selectable = try? c.decodeIfPresent(Bool.self, forKey: .selectable)
    }

    private enum CodingKeys: String, CodingKey {
        case layout, direction, nodes, edges, selectable
    }
}

public struct McpPanelIntervalTrackSpec: Sendable, Equatable, Hashable, Codable {
    public let mode: String?
    public let totalMs: UInt64?
    public let unitLabel: String?
    public let intervals: [IntervalTrackEntry]

    public init(
        mode: String? = "waterfall",
        totalMs: UInt64? = nil,
        unitLabel: String? = "ms",
        intervals: [IntervalTrackEntry] = []
    ) {
        self.mode = mode
        self.totalMs = totalMs
        self.unitLabel = unitLabel
        self.intervals = intervals
    }

    private enum CodingKeys: String, CodingKey {
        case mode
        case totalMs = "total_ms"
        case unitLabel = "unit_label"
        case intervals
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        mode = try? c.decodeIfPresent(String.self, forKey: .mode)
        totalMs = try? c.decodeIfPresent(UInt64.self, forKey: .totalMs)
        unitLabel = try? c.decodeIfPresent(String.self, forKey: .unitLabel)
        intervals = (try? c.decodeIfPresent([IntervalTrackEntry].self, forKey: .intervals)) ?? []
    }
}

public struct McpPanelChoiceCardMetric: Sendable, Equatable, Hashable, Codable {
    public let label: String
    public let value: String
    public let tone: String?

    public init(label: String, value: String, tone: String? = nil) {
        self.label = label
        self.value = value
        self.tone = tone
    }
}

public struct McpPanelChoiceCardOption: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let id: String
    public let title: String
    public let badge: String?
    public let recommended: Bool
    public let risk: String?
    public let reversible: Bool?
    public let summary: String?
    public let pros: [String]
    public let cons: [String]
    public let metrics: [McpPanelChoiceCardMetric]
    public let defaultSelected: Bool
    public let swatches: [String]

    public init(
        id: String,
        title: String,
        badge: String? = nil,
        recommended: Bool = false,
        risk: String? = nil,
        reversible: Bool? = nil,
        summary: String? = nil,
        pros: [String] = [],
        cons: [String] = [],
        metrics: [McpPanelChoiceCardMetric] = [],
        defaultSelected: Bool = false,
        swatches: [String] = []
    ) {
        self.id = id
        self.title = title
        self.badge = badge
        self.recommended = recommended
        self.risk = risk
        self.reversible = reversible
        self.summary = summary
        self.pros = pros
        self.cons = cons
        self.metrics = metrics
        self.defaultSelected = defaultSelected
        self.swatches = swatches
    }

    private enum CodingKeys: String, CodingKey {
        case id, title, badge, recommended, risk, reversible, summary, pros, cons, metrics, swatches
        case defaultSelected = "default_selected"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        title = try c.decode(String.self, forKey: .title)
        badge = try? c.decodeIfPresent(String.self, forKey: .badge)
        recommended = (try? c.decodeIfPresent(Bool.self, forKey: .recommended)) ?? false
        risk = try? c.decodeIfPresent(String.self, forKey: .risk)
        reversible = try? c.decodeIfPresent(Bool.self, forKey: .reversible)
        summary = try? c.decodeIfPresent(String.self, forKey: .summary)
        pros = (try? c.decodeIfPresent([String].self, forKey: .pros)) ?? []
        cons = (try? c.decodeIfPresent([String].self, forKey: .cons)) ?? []
        metrics = (try? c.decodeIfPresent([McpPanelChoiceCardMetric].self, forKey: .metrics)) ?? []
        defaultSelected = (try? c.decodeIfPresent(Bool.self, forKey: .defaultSelected)) ?? false
        swatches = (try? c.decodeIfPresent([String].self, forKey: .swatches)) ?? []
    }
}

public struct McpPanelChoiceCardsSpec: Sendable, Equatable, Hashable, Codable {
    public static let customOptionId = "__custom__"

    public let selectionMode: String?
    public let options: [McpPanelChoiceCardOption]
    public let allowCustom: Bool
    public let customLabel: String?
    public let customPlaceholder: String?

    public init(
        selectionMode: String? = "single",
        options: [McpPanelChoiceCardOption] = [],
        allowCustom: Bool = true,
        customLabel: String? = nil,
        customPlaceholder: String? = nil
    ) {
        self.selectionMode = selectionMode
        self.options = options
        self.allowCustom = allowCustom
        self.customLabel = customLabel
        self.customPlaceholder = customPlaceholder
    }

    private enum CodingKeys: String, CodingKey {
        case selectionMode = "selection_mode"
        case options
        case allowCustom = "allow_custom"
        case customLabel = "custom_label"
        case customPlaceholder = "custom_placeholder"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        selectionMode = try? c.decodeIfPresent(String.self, forKey: .selectionMode)
        options = (try? c.decodeIfPresent([McpPanelChoiceCardOption].self, forKey: .options)) ?? []
        allowCustom = (try? c.decodeIfPresent(Bool.self, forKey: .allowCustom)) ?? true
        customLabel = try? c.decodeIfPresent(String.self, forKey: .customLabel)
        customPlaceholder = try? c.decodeIfPresent(String.self, forKey: .customPlaceholder)
    }
}

public struct McpPanelSection: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let explicitId: String?
    public var id: String {
        if let explicitId, !explicitId.isEmpty { return explicitId }
        let kindTag = kind ?? "kv"
        let payloadTag: String
        if let p = codeDiff?.filePath ?? codeDiff?.diffText?.prefix(24).description {
            payloadTag = p
        } else if let p = logStream?.rawLog?.prefix(24).description {
            payloadTag = p
        } else if let p = jsonTree?.jsonText.prefix(24).description {
            payloadTag = p
        } else if let p = artifactCanvas?.items.first?.id {
            payloadTag = p
        } else if let p = nodeGraph?.nodes.first?.id {
            payloadTag = p
        } else if let p = intervalTrack?.intervals.first?.id {
            payloadTag = p
        } else if let p = choiceCards?.options.first?.id {
            payloadTag = p
        } else {
            payloadTag = "\(items.count)"
        }
        return "\(kindTag)::\(title)::\(payloadTag)"
    }
    public func resolvedId(at index: Int) -> String {
        if let explicitId, !explicitId.isEmpty { return explicitId }
        return "section_\(index)"
    }
    public let title: String
    public let items: [McpPanelSectionItem]
    public let kind: String?
    public let codeDiff: McpPanelCodeDiffSpec?
    public let logStream: McpPanelLogStreamSpec?
    public let jsonTree: McpPanelJsonTreeSpec?
    public let artifactCanvas: McpPanelArtifactCanvasSpec?
    public let nodeGraph: McpPanelNodeGraphSpec?
    public let intervalTrack: McpPanelIntervalTrackSpec?
    public let choiceCards: McpPanelChoiceCardsSpec?

    public var heading: String { title }

    public init(
        id: String? = nil,
        title: String,
        items: [McpPanelSectionItem] = [],
        kind: String? = nil,
        codeDiff: McpPanelCodeDiffSpec? = nil,
        logStream: McpPanelLogStreamSpec? = nil,
        jsonTree: McpPanelJsonTreeSpec? = nil,
        artifactCanvas: McpPanelArtifactCanvasSpec? = nil,
        nodeGraph: McpPanelNodeGraphSpec? = nil,
        intervalTrack: McpPanelIntervalTrackSpec? = nil,
        choiceCards: McpPanelChoiceCardsSpec? = nil
    ) {
        self.explicitId = id
        self.title = title
        self.items = items
        self.kind = kind
        self.codeDiff = codeDiff
        self.logStream = logStream
        self.jsonTree = jsonTree
        self.artifactCanvas = artifactCanvas
        self.nodeGraph = nodeGraph
        self.intervalTrack = intervalTrack
        self.choiceCards = choiceCards
    }

    public init(heading: String, items: [McpPanelSectionItem]) {
        self.init(title: heading, items: items)
    }

    private enum CodingKeys: String, CodingKey {
        case explicitId = "id"
        case title
        case heading
        case items
        case kind
        case codeDiff = "code_diff"
        case logStream = "log_stream"
        case jsonTree = "json_tree"
        case artifactCanvas = "artifact_canvas"
        case nodeGraph = "node_graph"
        case intervalTrack = "interval_track"
        case choiceCards = "choice_cards"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        explicitId = try? c.decodeIfPresent(String.self, forKey: .explicitId)
        let decodedTitle = (try? c.decodeIfPresent(String.self, forKey: .title)) ?? ""
        if !decodedTitle.isEmpty {
            title = decodedTitle
        } else {
            title = (try? c.decodeIfPresent(String.self, forKey: .heading)) ?? ""
        }
        items = (try? c.decode([McpPanelSectionItem].self, forKey: .items)) ?? []
        kind = try? c.decodeIfPresent(String.self, forKey: .kind)
        codeDiff = try? c.decodeIfPresent(McpPanelCodeDiffSpec.self, forKey: .codeDiff)
        logStream = try? c.decodeIfPresent(McpPanelLogStreamSpec.self, forKey: .logStream)
        jsonTree = try? c.decodeIfPresent(McpPanelJsonTreeSpec.self, forKey: .jsonTree)
        artifactCanvas = try? c.decodeIfPresent(McpPanelArtifactCanvasSpec.self, forKey: .artifactCanvas)
        nodeGraph = try? c.decodeIfPresent(McpPanelNodeGraphSpec.self, forKey: .nodeGraph)
        intervalTrack = try? c.decodeIfPresent(McpPanelIntervalTrackSpec.self, forKey: .intervalTrack)
        choiceCards = try? c.decodeIfPresent(McpPanelChoiceCardsSpec.self, forKey: .choiceCards)
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encodeIfPresent(explicitId, forKey: .explicitId)
        try c.encode(title, forKey: .title)
        try c.encode(items, forKey: .items)
        try c.encodeIfPresent(kind, forKey: .kind)
        try c.encodeIfPresent(codeDiff, forKey: .codeDiff)
        try c.encodeIfPresent(logStream, forKey: .logStream)
        try c.encodeIfPresent(jsonTree, forKey: .jsonTree)
        try c.encodeIfPresent(artifactCanvas, forKey: .artifactCanvas)
        try c.encodeIfPresent(nodeGraph, forKey: .nodeGraph)
        try c.encodeIfPresent(intervalTrack, forKey: .intervalTrack)
        try c.encodeIfPresent(choiceCards, forKey: .choiceCards)
    }
}

public struct McpPanelFieldOption: Sendable, Equatable, Hashable, Codable, Identifiable {
    public var id: String { value }
    public let value: String
    public let label: String

    public init(value: String, label: String) {
        self.value = value
        self.label = label
    }
}

public struct McpPanelField: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let id: String
    public let label: String
    public let fieldType: McpPanelFieldType
    public let required: Bool
    public let defaultValue: McpPanelFieldValue?
    public let placeholder: String?
    public let options: [McpPanelFieldOption]
    public let min: Double?
    public let max: Double?

    public init(
        id: String,
        label: String,
        fieldType: McpPanelFieldType,
        required: Bool = false,
        defaultValue: McpPanelFieldValue? = nil,
        placeholder: String? = nil,
        options: [McpPanelFieldOption] = [],
        min: Double? = nil,
        max: Double? = nil
    ) {
        self.id = id
        self.label = label
        self.fieldType = fieldType
        self.required = required
        self.defaultValue = defaultValue
        self.placeholder = placeholder
        self.options = options
        self.min = min
        self.max = max
    }

    private enum CodingKeys: String, CodingKey {
        case id
        case label
        case fieldType = "field_type"
        case required
        case defaultValue = "default_value"
        case placeholder
        case options
        case min
        case max
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = (try? c.decode(String.self, forKey: .id)) ?? UUID().uuidString
        label = (try? c.decode(String.self, forKey: .label)) ?? id
        let typeRaw = (try? c.decode(String.self, forKey: .fieldType)) ?? "text"
        fieldType = McpPanelFieldType(rawValue: typeRaw) ?? .text
        required = (try? c.decode(Bool.self, forKey: .required)) ?? false
        defaultValue = try? c.decodeIfPresent(McpPanelFieldValue.self, forKey: .defaultValue)
        placeholder = try? c.decodeIfPresent(String.self, forKey: .placeholder)
        options = (try? c.decode([McpPanelFieldOption].self, forKey: .options)) ?? []
        min = try? c.decodeIfPresent(Double.self, forKey: .min)
        max = try? c.decodeIfPresent(Double.self, forKey: .max)
    }
}

public struct McpPanelAction: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let id: String
    public let label: String
    public let style: McpPanelActionStyle

    public init(id: String, label: String, style: McpPanelActionStyle = .secondary) {
        self.id = id
        self.label = label
        self.style = style
    }

    private enum CodingKeys: String, CodingKey {
        case id
        case label
        case style
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = (try? c.decode(String.self, forKey: .id)) ?? "confirm"
        label = (try? c.decode(String.self, forKey: .label)) ?? "Confirm"
        let styleRaw = (try? c.decode(String.self, forKey: .style)) ?? "secondary"
        style = McpPanelActionStyle(rawValue: styleRaw) ?? .secondary
    }
}

/// Canonical panel specification stored in `mcp_panel_requests.payload_json`.
/// Mirrors Rust `holm_ir::a2ui_adapter::CanonicalPanelSpec` field-for-field.
public struct McpPanelPayload: Sendable, Equatable, Hashable, Codable {
    public let schemaVersion: Int
    public let panelKind: String
    public let title: String
    public let summary: String
    public let islandId: String?
    public let sections: [McpPanelSection]
    public let fields: [McpPanelField]
    public let actions: [McpPanelAction]
    public let allowComment: Bool
    public let degradedComponents: [String]
    public let preset: String?

    public init(
        schemaVersion: Int = 1,
        panelKind: String,
        title: String,
        summary: String,
        islandId: String? = nil,
        sections: [McpPanelSection] = [],
        fields: [McpPanelField] = [],
        actions: [McpPanelAction] = [],
        allowComment: Bool = false,
        degradedComponents: [String] = [],
        preset: String? = nil
    ) {
        self.schemaVersion = schemaVersion
        self.panelKind = panelKind
        self.title = title
        self.summary = summary
        self.islandId = islandId
        self.sections = sections
        self.fields = fields
        self.actions = actions
        self.allowComment = allowComment
        self.degradedComponents = degradedComponents
        self.preset = preset
    }

    private enum CodingKeys: String, CodingKey {
        case schemaVersion = "schema_version"
        case kind
        case legacyPanelKind = "panel_kind"
        case title
        case summary
        case islandId = "island_id"
        case sections
        case fields
        case actions
        case allowComment = "allow_comment"
        case degradedComponents = "degraded_components"
        case preset
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        schemaVersion = (try? c.decode(Int.self, forKey: .schemaVersion)) ?? 1
        let primaryKind = (try? c.decodeIfPresent(String.self, forKey: .kind))?
            .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if !primaryKind.isEmpty {
            panelKind = primaryKind
        } else {
            let legacyKind = (try? c.decodeIfPresent(String.self, forKey: .legacyPanelKind))?
                .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            panelKind = legacyKind
        }
        title = (try? c.decode(String.self, forKey: .title)) ?? ""
        summary = (try? c.decode(String.self, forKey: .summary)) ?? ""
        islandId = try? c.decodeIfPresent(String.self, forKey: .islandId)
        sections = (try? c.decode([McpPanelSection].self, forKey: .sections)) ?? []
        fields = (try? c.decode([McpPanelField].self, forKey: .fields)) ?? []
        actions = (try? c.decode([McpPanelAction].self, forKey: .actions)) ?? []
        allowComment = (try? c.decode(Bool.self, forKey: .allowComment)) ?? false
        degradedComponents = (try? c.decode([String].self, forKey: .degradedComponents)) ?? []
        let rawPreset = (try? c.decodeIfPresent(String.self, forKey: .preset))?
            .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        preset = rawPreset.isEmpty ? nil : rawPreset
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(schemaVersion, forKey: .schemaVersion)
        try c.encode(panelKind, forKey: .kind)
        try c.encode(title, forKey: .title)
        try c.encode(summary, forKey: .summary)
        try c.encodeIfPresent(islandId, forKey: .islandId)
        try c.encode(sections, forKey: .sections)
        try c.encode(fields, forKey: .fields)
        try c.encode(actions, forKey: .actions)
        try c.encode(allowComment, forKey: .allowComment)
        try c.encode(degradedComponents, forKey: .degradedComponents)
        try c.encodeIfPresent(preset, forKey: .preset)
    }

    public static func decode(
        from payloadJson: String,
        fallbackTitle: String,
        fallbackSummary: String,
        fallbackPanelKind: String
    ) -> McpPanelPayload {
        let trimmedFallbackKind = fallbackPanelKind.trimmingCharacters(in: .whitespacesAndNewlines)
        let resolvedFallbackKind = trimmedFallbackKind.isEmpty ? "approval" : trimmedFallbackKind

        if let data = payloadJson.data(using: .utf8),
           let decoded = try? JSONDecoder().decode(McpPanelPayload.self, from: data) {
            let effectiveKind = decoded.panelKind.isEmpty ? resolvedFallbackKind : decoded.panelKind
            let effectiveTitle = decoded.title.isEmpty ? fallbackTitle : decoded.title
            let effectiveSummary = decoded.summary.isEmpty ? fallbackSummary : decoded.summary
            let effectiveActions = decoded.actions.isEmpty
                ? [McpPanelAction(id: "confirm", label: "Confirm", style: .primary)]
                : decoded.actions
            return McpPanelPayload(
                schemaVersion: decoded.schemaVersion,
                panelKind: effectiveKind,
                title: effectiveTitle,
                summary: effectiveSummary,
                islandId: decoded.islandId,
                sections: decoded.sections,
                fields: decoded.fields,
                actions: effectiveActions,
                allowComment: decoded.allowComment,
                degradedComponents: decoded.degradedComponents,
                preset: decoded.preset
            )
        }
        return McpPanelPayload(
            schemaVersion: 1,
            panelKind: resolvedFallbackKind,
            title: fallbackTitle,
            summary: fallbackSummary,
            islandId: nil,
            sections: [],
            fields: [],
            actions: [McpPanelAction(id: "confirm", label: "Confirm", style: .primary)],
            allowComment: false,
            degradedComponents: []
        )
    }
}

/// Editable draft state for one field in the decision panel.
public struct McpPanelFieldDraft: Sendable, Equatable, Hashable {
    public var textValue: String
    public var boolValue: Bool

    public init(textValue: String = "", boolValue: Bool = false) {
        self.textValue = textValue
        self.boolValue = boolValue
    }

    public static func initial(for field: McpPanelField) -> McpPanelFieldDraft {
        switch field.fieldType {
        case .bool:
            return McpPanelFieldDraft(textValue: "", boolValue: field.defaultValue?.boolValue ?? false)
        case .enum:
            if let def = field.defaultValue?.stringDisplay, !def.isEmpty {
                return McpPanelFieldDraft(textValue: def, boolValue: false)
            }
            if let first = field.options.first {
                return McpPanelFieldDraft(textValue: first.value, boolValue: false)
            }
            return McpPanelFieldDraft()
        case .text, .multiline, .number:
            let def = field.defaultValue?.stringDisplay ?? ""
            return McpPanelFieldDraft(textValue: def, boolValue: false)
        }
    }
}

public struct McpPanelValidationOutcome: Sendable, Equatable {
    public let errors: [String: String]
    public let typedValues: [String: McpPanelFieldValue]

    public var isValid: Bool { errors.isEmpty }
}

public enum McpPanelPayloadValidator {
    /// Validates user drafts against `payload.fields` and produces typed JSON values.
    public static func validate(
        payload: McpPanelPayload,
        drafts: [String: McpPanelFieldDraft],
        isEnglish: Bool
    ) -> McpPanelValidationOutcome {
        var errors: [String: String] = [:]
        var typed: [String: McpPanelFieldValue] = [:]

        for field in payload.fields {
            let draft = drafts[field.id] ?? McpPanelFieldDraft.initial(for: field)
            switch field.fieldType {
            case .text, .multiline:
                let trimmed = draft.textValue.trimmingCharacters(in: .whitespacesAndNewlines)
                if field.required && trimmed.isEmpty {
                    errors[field.id] = isEnglish ? "This field is required." : "此项为必填项。"
                } else if !trimmed.isEmpty {
                    typed[field.id] = .string(draft.textValue)
                }

            case .number:
                let trimmed = draft.textValue.trimmingCharacters(in: .whitespacesAndNewlines)
                if trimmed.isEmpty {
                    if field.required {
                        errors[field.id] = isEnglish ? "Please enter a number." : "请输入数字。"
                    }
                } else if let num = Double(trimmed), num.isFinite {
                    if let minVal = field.min, num < minVal {
                        errors[field.id] = isEnglish
                            ? "Must be at least \(formatBound(minVal))."
                            : "不能小于 \(formatBound(minVal))。"
                    } else if let maxVal = field.max, num > maxVal {
                        errors[field.id] = isEnglish
                            ? "Must be at most \(formatBound(maxVal))."
                            : "不能大于 \(formatBound(maxVal))。"
                    } else {
                        typed[field.id] = .number(num)
                    }
                } else {
                    errors[field.id] = isEnglish ? "Please enter a valid number." : "请输入有效数字。"
                }

            case .bool:
                typed[field.id] = .bool(draft.boolValue)

            case .enum:
                let selected = draft.textValue.trimmingCharacters(in: .whitespacesAndNewlines)
                let validValues = Set(field.options.map(\.value))
                if selected.isEmpty {
                    if field.required {
                        errors[field.id] = isEnglish ? "Please select an option." : "请选择一项。"
                    }
                } else if !validValues.isEmpty && !validValues.contains(selected) {
                    errors[field.id] = isEnglish ? "Please select a valid option." : "请选择有效选项。"
                } else {
                    typed[field.id] = .string(selected)
                }
            }
        }

        return McpPanelValidationOutcome(errors: errors, typedValues: typed)
    }

    /// Collects best-effort typed values without blocking on required-field checks
    /// (used for destructive actions such as Reject so the user is never trapped).
    public static func collectBestEffortValues(
        payload: McpPanelPayload,
        drafts: [String: McpPanelFieldDraft]
    ) -> [String: McpPanelFieldValue] {
        var typed: [String: McpPanelFieldValue] = [:]
        for field in payload.fields {
            let draft = drafts[field.id] ?? McpPanelFieldDraft.initial(for: field)
            switch field.fieldType {
            case .text, .multiline, .enum:
                let trimmed = draft.textValue.trimmingCharacters(in: .whitespacesAndNewlines)
                if !trimmed.isEmpty {
                    typed[field.id] = .string(draft.textValue)
                }
            case .number:
                let trimmed = draft.textValue.trimmingCharacters(in: .whitespacesAndNewlines)
                if let num = Double(trimmed), num.isFinite {
                    typed[field.id] = .number(num)
                }
            case .bool:
                typed[field.id] = .bool(draft.boolValue)
            }
        }
        return typed
    }

    public static func encodeResponseJson(
        actionId: String,
        actionLabel: String? = nil,
        values: [String: McpPanelFieldValue],
        comment: String?,
        selections: [String: [String]] = [:],
        annotations: [McpPanelAnnotation] = []
    ) throws -> String {
        let trimmedComment = comment?.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedLabel = actionLabel?.trimmingCharacters(in: .whitespacesAndNewlines)
        let payload = McpPanelResponseEnvelope(
            actionId: actionId,
            actionLabel: (trimmedLabel?.isEmpty == false) ? trimmedLabel : nil,
            values: values,
            comment: (trimmedComment?.isEmpty == false) ? trimmedComment : nil,
            selections: selections,
            annotations: Array(annotations.prefix(30))
        )
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
        let data = try encoder.encode(payload)
        return String(decoding: data, as: UTF8.self)
    }

    private static func formatBound(_ v: Double) -> String {
        if v.isFinite, v.rounded() == v {
            return String(Int64(v))
        }
        return String(v)
    }
}

private struct McpPanelResponseEnvelope: Codable {
    let actionId: String
    let actionLabel: String?
    let values: [String: McpPanelFieldValue]
    let comment: String?
    let selections: [String: [String]]
    let annotations: [McpPanelAnnotation]

    private enum CodingKeys: String, CodingKey {
        case actionId = "action_id"
        case actionLabel = "action_label"
        case values
        case comment
        case selections
        case annotations
    }
}
