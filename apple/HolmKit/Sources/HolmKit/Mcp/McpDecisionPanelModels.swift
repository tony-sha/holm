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

public struct McpPanelSection: Sendable, Equatable, Hashable, Codable, Identifiable {
    public var id: String { "\(heading)::\(items.count)" }
    public let heading: String
    public let items: [McpPanelSectionItem]

    public init(heading: String, items: [McpPanelSectionItem]) {
        self.heading = heading
        self.items = items
    }

    private enum CodingKeys: String, CodingKey {
        case heading
        case items
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        heading = (try? c.decode(String.self, forKey: .heading)) ?? ""
        items = (try? c.decode([McpPanelSectionItem].self, forKey: .items)) ?? []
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
public struct McpPanelPayload: Sendable, Equatable, Hashable, Codable {
    public let panelKind: String
    public let title: String
    public let summary: String
    public let sections: [McpPanelSection]
    public let fields: [McpPanelField]
    public let actions: [McpPanelAction]
    public let allowComment: Bool
    public let degradedComponents: [String]

    public init(
        panelKind: String,
        title: String,
        summary: String,
        sections: [McpPanelSection] = [],
        fields: [McpPanelField] = [],
        actions: [McpPanelAction] = [],
        allowComment: Bool = false,
        degradedComponents: [String] = []
    ) {
        self.panelKind = panelKind
        self.title = title
        self.summary = summary
        self.sections = sections
        self.fields = fields
        self.actions = actions
        self.allowComment = allowComment
        self.degradedComponents = degradedComponents
    }

    private enum CodingKeys: String, CodingKey {
        case panelKind = "panel_kind"
        case title
        case summary
        case sections
        case fields
        case actions
        case allowComment = "allow_comment"
        case degradedComponents = "degraded_components"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        panelKind = (try? c.decode(String.self, forKey: .panelKind)) ?? "approval"
        title = (try? c.decode(String.self, forKey: .title)) ?? ""
        summary = (try? c.decode(String.self, forKey: .summary)) ?? ""
        sections = (try? c.decode([McpPanelSection].self, forKey: .sections)) ?? []
        fields = (try? c.decode([McpPanelField].self, forKey: .fields)) ?? []
        actions = (try? c.decode([McpPanelAction].self, forKey: .actions)) ?? []
        allowComment = (try? c.decode(Bool.self, forKey: .allowComment)) ?? false
        degradedComponents = (try? c.decode([String].self, forKey: .degradedComponents)) ?? []
    }

    public static func decode(
        from payloadJson: String,
        fallbackTitle: String,
        fallbackSummary: String,
        fallbackPanelKind: String
    ) -> McpPanelPayload {
        if let data = payloadJson.data(using: .utf8),
           let decoded = try? JSONDecoder().decode(McpPanelPayload.self, from: data) {
            let effectiveTitle = decoded.title.isEmpty ? fallbackTitle : decoded.title
            let effectiveSummary = decoded.summary.isEmpty ? fallbackSummary : decoded.summary
            let effectiveActions = decoded.actions.isEmpty
                ? [McpPanelAction(id: "confirm", label: "Confirm", style: .primary)]
                : decoded.actions
            return McpPanelPayload(
                panelKind: decoded.panelKind.isEmpty ? fallbackPanelKind : decoded.panelKind,
                title: effectiveTitle,
                summary: effectiveSummary,
                sections: decoded.sections,
                fields: decoded.fields,
                actions: effectiveActions,
                allowComment: decoded.allowComment,
                degradedComponents: decoded.degradedComponents
            )
        }
        return McpPanelPayload(
            panelKind: fallbackPanelKind,
            title: fallbackTitle,
            summary: fallbackSummary,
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
        values: [String: McpPanelFieldValue],
        comment: String?
    ) throws -> String {
        let trimmedComment = comment?.trimmingCharacters(in: .whitespacesAndNewlines)
        let payload = McpPanelResponseEnvelope(
            actionId: actionId,
            values: values,
            comment: (trimmedComment?.isEmpty == false) ? trimmedComment : nil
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
    let values: [String: McpPanelFieldValue]
    let comment: String?

    private enum CodingKeys: String, CodingKey {
        case actionId = "action_id"
        case values
        case comment
    }
}
