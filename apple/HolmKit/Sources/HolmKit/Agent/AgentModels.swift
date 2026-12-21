import Foundation

// MARK: - Conversation & Wire Models

public enum AgentMessageRole: String, Sendable, Equatable, Codable {
    case system
    case user
    case assistant
    case tool
}

public struct AgentToolCall: Sendable, Equatable, Codable {
    public let id: String
    public let name: String
    public let argsJson: String

    public init(id: String, name: String, argsJson: String) {
        self.id = id
        self.name = name
        self.argsJson = argsJson
    }
}

public struct AgentChatMessage: Sendable, Equatable, Codable {
    public let role: AgentMessageRole
    public let contentText: String
    public let toolCalls: [AgentToolCall]
    public let toolCallId: String?
    public let toolName: String?
    public let imageDataUrl: String?

    public init(
        role: AgentMessageRole,
        contentText: String,
        toolCalls: [AgentToolCall] = [],
        toolCallId: String? = nil,
        toolName: String? = nil,
        imageDataUrl: String? = nil
    ) {
        self.role = role
        self.contentText = contentText
        self.toolCalls = toolCalls
        self.toolCallId = toolCallId
        self.toolName = toolName
        self.imageDataUrl = imageDataUrl
    }

    /// Returns a copy with any inline vision `imageDataUrl` stripped for text-only model fallback.
    public func withoutImage() -> AgentChatMessage {
        guard imageDataUrl != nil else { return self }
        return AgentChatMessage(
            role: role,
            contentText: contentText,
            toolCalls: toolCalls,
            toolCallId: toolCallId,
            toolName: toolName,
            imageDataUrl: nil
        )
    }
}

public struct AgentChatRequestParams: Sendable, Equatable {
    public let protocolFamily: ProtocolFamily
    public let baseURL: String
    public let modelId: String
    public let systemPrompt: String
    public let messages: [AgentChatMessage]
    public let toolsJson: String?
    public let stream: Bool
    public let temperature: Double
    public let maxTokens: UInt32?
    public let timeoutSecs: UInt32
    public let hasAPIKey: Bool
    public let isReasoningModel: Bool?

    public init(
        protocolFamily: ProtocolFamily = .openAICompatible,
        baseURL: String = "http://127.0.0.1:3425/v1",
        modelId: String = "",
        systemPrompt: String,
        messages: [AgentChatMessage],
        toolsJson: String? = nil,
        stream: Bool = true,
        temperature: Double = 0.2,
        maxTokens: UInt32? = nil,
        timeoutSecs: UInt32 = 90,
        hasAPIKey: Bool = false,
        isReasoningModel: Bool? = nil
    ) {
        self.protocolFamily = protocolFamily
        self.baseURL = baseURL
        self.modelId = modelId
        self.systemPrompt = systemPrompt
        self.messages = messages
        self.toolsJson = toolsJson
        self.stream = stream
        self.temperature = temperature
        self.maxTokens = maxTokens
        self.timeoutSecs = timeoutSecs
        self.hasAPIKey = hasAPIKey
        self.isReasoningModel = isReasoningModel
    }
}

public struct AgentChatResponse: Sendable, Equatable {
    public let text: String
    public let toolCalls: [AgentToolCall]
    public let finishReason: String?

    public init(
        text: String,
        toolCalls: [AgentToolCall] = [],
        finishReason: String? = nil
    ) {
        self.text = text
        self.toolCalls = toolCalls
        self.finishReason = finishReason
    }
}

public struct AgentSseChunk: Sendable, Equatable {
    public let textDelta: String
    public let toolCallDeltas: [AgentToolCall]
    public let done: Bool
    public let finishReason: String?

    public init(
        textDelta: String,
        toolCallDeltas: [AgentToolCall] = [],
        done: Bool = false,
        finishReason: String? = nil
    ) {
        self.textDelta = textDelta
        self.toolCallDeltas = toolCallDeltas
        self.done = done
        self.finishReason = finishReason
    }
}

// MARK: - Run Context

public struct AgentRunContext: Sendable, Equatable {
    public static let defaultContextWindowTokens: Int = 32_000
    public static let compactModelWindowThreshold: Int = 8_192

    public let activeIslandId: String?
    public let focusedNodeId: String?
    public let focusedRecordId: String?
    public let allowedExportRoots: [String]
    public let locale: String
    public let platformUsesFilePicker: Bool
    public let contextWindowTokens: Int
    public let toolProfile: AgentToolProfileModel
    public let supportsVision: Bool
    public let forceJsonProtocol: Bool
    public let stream: Bool
    public let temperature: Double

    public init(
        activeIslandId: String? = nil,
        focusedNodeId: String? = nil,
        focusedRecordId: String? = nil,
        allowedExportRoots: [String] = [],
        locale: String = "zh-Hans",
        platformUsesFilePicker: Bool? = nil,
        contextWindowTokens: Int = Self.defaultContextWindowTokens,
        toolProfile: AgentToolProfileModel? = nil,
        supportsVision: Bool = true,
        forceJsonProtocol: Bool = false,
        stream: Bool = true,
        temperature: Double = 0.2
    ) {
        self.activeIslandId = activeIslandId
        self.focusedNodeId = focusedNodeId
        self.focusedRecordId = focusedRecordId
        self.allowedExportRoots = allowedExportRoots
        self.locale = locale
        #if os(iOS)
        self.platformUsesFilePicker = platformUsesFilePicker ?? true
        #else
        self.platformUsesFilePicker = platformUsesFilePicker ?? false
        #endif
        self.contextWindowTokens = max(1_024, contextWindowTokens)
        self.toolProfile = toolProfile ?? (self.contextWindowTokens < Self.compactModelWindowThreshold ? .core : .full)
        self.supportsVision = supportsVision
        self.forceJsonProtocol = forceJsonProtocol
        self.stream = stream
        self.temperature = temperature
    }
}

// MARK: - Rich Event Stream (Zero Technical Jargon)

public enum AgentPreviewKind: String, Sendable, Equatable, Codable {
    case theme
    case layout
    case patch
    case createIsland
    case rollback
}

public struct AgentPreviewProposal: Sendable, Equatable, Codable {
    public let previewId: String
    public let toolName: String
    public let kind: AgentPreviewKind
    public let islandId: String?
    public let summary: String
    public let payloadJson: String

    public init(
        previewId: String,
        toolName: String,
        kind: AgentPreviewKind,
        islandId: String?,
        summary: String,
        payloadJson: String
    ) {
        self.previewId = previewId
        self.toolName = toolName
        self.kind = kind
        self.islandId = islandId
        self.summary = summary
        self.payloadJson = payloadJson
    }
}

public enum AgentBatchKind: String, Sendable, Equatable, Codable {
    case batchMutation
    case exportHtml
    case syncMarkdown
}

public struct AgentBatchProposal: Sendable, Equatable, Codable {
    public let previewId: String
    public let kind: AgentBatchKind
    public let summary: String
    public let itemCount: Int
    public let payloadJson: String

    public init(
        previewId: String,
        kind: AgentBatchKind,
        summary: String,
        itemCount: Int,
        payloadJson: String
    ) {
        self.previewId = previewId
        self.kind = kind
        self.summary = summary
        self.itemCount = itemCount
        self.payloadJson = payloadJson
    }
}

public struct AgentFieldAdditionProposal: Sendable, Equatable, Codable {
    public let islandId: String?
    public let entity: String?
    public let unknownFields: [String]
    public let originalArgsJson: String
    public let summary: String
    public let payloadJson: String

    public init(
        islandId: String?,
        entity: String?,
        unknownFields: [String],
        originalArgsJson: String,
        summary: String,
        payloadJson: String
    ) {
        self.islandId = islandId
        self.entity = entity
        self.unknownFields = unknownFields
        self.originalArgsJson = originalArgsJson
        self.summary = summary
        self.payloadJson = payloadJson
    }
}

public struct AgentUndoNotice: Sendable, Equatable, Codable {
    public let undoToken: String
    public let label: String
    public let islandId: String?
    public let routedFromOtherIsland: Bool
    public let expiresAfterSecs: TimeInterval

    public init(
        undoToken: String,
        label: String,
        islandId: String?,
        routedFromOtherIsland: Bool = false,
        expiresAfterSecs: TimeInterval = 5.0
    ) {
        self.undoToken = undoToken
        self.label = label
        self.islandId = islandId
        self.routedFromOtherIsland = routedFromOtherIsland
        self.expiresAfterSecs = expiresAfterSecs
    }
}

public enum AgentEndReason: Sendable, Equatable {
    case completed
    case cancelled
    case stalled(message: String)
    case maxTurnsReached(turns: Int, message: String)
    case offlineFallback(message: String)
    case error(message: String)
}

public enum AgentEvent: Sendable, Equatable {
    case agentStart(sessionId: String, turnBudget: Int)
    case turnStart(turnIndex: Int)
    case textDelta(String)
    case toolStart(callId: String, toolName: String, humanStatusLabel: String)
    case toolEnd(callId: String, toolName: String, ok: Bool, humanLabel: String, errorCode: String?)
    case previewReady(AgentPreviewProposal)
    case undoAvailable(AgentUndoNotice)
    case batchProposalReady(AgentBatchProposal)
    case fieldAdditionProposalReady(AgentFieldAdditionProposal)
    case compactionApplied(savedTokens: Int, humanNotice: String)
    case notice(humanMessage: String)
    case turnEnd(turnIndex: Int, toolCallCount: Int)
    case agentEnd(reason: AgentEndReason, finalText: String)
}

// MARK: - Human-Friendly Status Copy (Strictly Zero Raw Function Names / Jargon)

public enum AgentStatusCopy {
    public static func humanStatusLabel(for toolName: String, locale: String = "zh-Hans") -> String {
        let isEn = locale.lowercased().hasPrefix("en")
        switch toolName {
        case "list_islands":
            return isEn ? "Looking through your islands…" : "正在查看你的小岛…"
        case "get_island_schema":
            return isEn ? "Checking this island's structure…" : "正在了解小岛结构…"
        case "query_records":
            return isEn ? "Looking through recent records…" : "正在翻看最近记录…"
        case "aggregate_records":
            return isEn ? "Calculating your summary…" : "正在帮你汇总统计…"
        case "get_recent_activity":
            return isEn ? "Reviewing recent activity across islands…" : "正在翻看最近动态…"
        case "add_record":
            return isEn ? "Saving a new record…" : "正在为你记下这条记录…"
        case "update_record":
            return isEn ? "Updating that record…" : "正在修改这条记录…"
        case "delete_record":
            return isEn ? "Removing that record…" : "正在移除这条记录…"
        case "propose_batch_mutation":
            return isEn ? "Preparing a review list for batch changes…" : "正在整理批量改动确认单…"
        case "export_html":
            return isEn ? "Preparing a webpage export…" : "正在准备网页导出…"
        case "sync_markdown":
            return isEn ? "Preparing Markdown folder sync…" : "正在准备笔记目录同步…"
        case "list_memories":
            return isEn ? "Checking your saved preferences…" : "正在翻看你的偏好习惯…"
        case "save_memory":
            return isEn ? "Remembering this preference…" : "正在记住这个偏好…"
        case "forget_memory":
            return isEn ? "Forgetting that preference…" : "正在移除这条偏好…"
        case "list_todos":
            return isEn ? "Checking your to-do list…" : "正在查看待办清单…"
        case "create_todo":
            return isEn ? "Adding a to-do item…" : "正在记下这条待办…"
        case "complete_todo":
            return isEn ? "Checking off that to-do…" : "正在标记待办完成…"
        case "schedule_reminder":
            return isEn ? "Setting up a reminder…" : "正在设定提醒…"
        case "set_theme":
            return isEn ? "Trying on a new look…" : "正在调整主题外观…"
        case "apply_layout_tweak":
            return isEn ? "Adjusting the layout…" : "正在调整页面布局…"
        case "get_ir_guide":
            return isEn ? "Checking design options…" : "正在查找可用的样式与布局…"
        case "patch_island":
            return isEn ? "Updating this island's layout…" : "正在调整小岛样式与结构…"
        case "create_island":
            return isEn ? "Drafting a new island…" : "正在起草新小岛预览…"
        case "dry_run_preview":
            return isEn ? "Checking how this looks with your data…" : "正在用你的真实数据试跑预览…"
        case "list_revisions":
            return isEn ? "Looking through past versions…" : "正在翻看历史版本…"
        case "preview_rollback":
            return isEn ? "Previewing that earlier version…" : "正在预览历史版本…"
        default:
            return isEn ? "Working on it…" : "正在处理…"
        }
    }

    public static func humanCompletionLabel(
        for toolName: String,
        ok: Bool,
        routedFromOtherIsland: Bool = false,
        locale: String = "zh-Hans"
    ) -> String {
        let isEn = locale.lowercased().hasPrefix("en")
        if !ok {
            return isEn ? "Needs another try" : "这一步需要再试一下"
        }
        switch toolName {
        case "add_record":
            if routedFromOtherIsland {
                return isEn ? "Saved to matching island" : "已归入对应小岛"
            }
            return isEn ? "Saved 1 record" : "已为你记下 1 条记录"
        case "update_record":
            return isEn ? "Updated 1 record" : "已更新 1 条记录"
        case "delete_record":
            return isEn ? "Removed 1 record" : "已移除 1 条记录"
        case "save_memory":
            return isEn ? "Preference saved" : "已记住这个偏好"
        case "forget_memory":
            return isEn ? "Preference removed" : "已移除这条偏好"
        case "create_todo":
            return isEn ? "To-do added" : "已记下待办"
        case "complete_todo":
            return isEn ? "To-do completed" : "已完成待办"
        case "schedule_reminder":
            return isEn ? "Reminder set" : "已设好提醒"
        case "set_theme", "apply_layout_tweak", "patch_island", "create_island", "preview_rollback":
            return isEn ? "Preview ready" : "预览已准备好"
        case "propose_batch_mutation", "export_html", "sync_markdown":
            return isEn ? "Ready for your confirmation" : "等待你确认后执行"
        case "dry_run_preview":
            return isEn ? "Check complete" : "检查完成"
        default:
            return isEn ? "Done" : "已完成"
        }
    }

    public static func stalledMessage(locale: String = "zh-Hans") -> String {
        locale.lowercased().hasPrefix("en")
            ? "Tried a few times without finishing. Try rephrasing or adjusting manually."
            : "尝试多次未顺利完成，换种说法或手动微调试试"
    }

    public static func maxTurnsMessage(locale: String = "zh-Hans") -> String {
        locale.lowercased().hasPrefix("en")
            ? "Completed several steps. Tap Continue to keep going."
            : "已完成多步处理，如需继续请点击「继续」"
    }

    public static func compactionNotice(locale: String = "zh-Hans") -> String {
        locale.lowercased().hasPrefix("en")
            ? "Long conversation — summarized earlier details"
            : "历史较长，已自动整理要点"
    }

    public static func textOnlyImageFallbackNotice(locale: String = "zh-Hans") -> String {
        locale.lowercased().hasPrefix("en")
            ? "This model cannot read images yet. Your photo stays attached locally for saving; add a note or switch to a vision model."
            : "当前模型暂不支持看图，已保留本地图片供保存时挂载，可补充文字或换视觉模型"
    }

    public static func offlineFallbackNotice(locale: String = "zh-Hans") -> String {
        locale.lowercased().hasPrefix("en")
            ? "Offline quick mode is active. Connect a model for deeper answers or estimates."
            : "当前为离线快捷模式，如需深度问答或智能估算可前往连接模型"
    }
}

// MARK: - SmartFormFill Structured Output

public enum SmartFormFieldSource: String, Sendable, Equatable, Codable {
    case manual
    case extracted
    case estimated
}

public struct SmartFormQuickAdjustment: Sendable, Equatable, Codable {
    public let field: String
    public let label: String
    public let value: HolmValue

    public init(field: String, label: String, value: HolmValue) {
        self.field = field
        self.label = label
        self.value = value
    }
}

public struct SmartFormFillOutput: Sendable, Equatable, Codable {
    public let fields: [String: HolmValue]
    public let sources: [String: SmartFormFieldSource]
    public let estimationNotes: [String: String]
    public let quickAdjustments: [SmartFormQuickAdjustment]
    public let diagnostics: [String]
    public let isOfflineFallback: Bool
    public let strippedImagesNotice: String?

    public init(
        fields: [String: HolmValue] = [:],
        sources: [String: SmartFormFieldSource] = [:],
        estimationNotes: [String: String] = [:],
        quickAdjustments: [SmartFormQuickAdjustment] = [],
        diagnostics: [String] = [],
        isOfflineFallback: Bool = false,
        strippedImagesNotice: String? = nil
    ) {
        self.fields = fields
        self.sources = sources
        self.estimationNotes = estimationNotes
        self.quickAdjustments = quickAdjustments
        self.diagnostics = diagnostics
        self.isOfflineFallback = isOfflineFallback
        self.strippedImagesNotice = strippedImagesNotice
    }

    /// Convenience list of field names whose value was estimated (shown with subtle amber dot).
    public var estimatedFieldNames: Set<String> {
        Set(sources.compactMap { $0.value == .estimated ? $0.key : nil })
    }

    /// Convenience list of field names extracted directly from user input.
    public var extractedFieldNames: Set<String> {
        Set(sources.compactMap { $0.value == .extracted ? $0.key : nil })
    }

    /// Decodes the JSON payload returned by Rust `validate_and_merge_smart_form_fill` / `extract_smart_form_offline`.
    public static func decode(
        from model: SmartFormFillResultModel,
        strippedImagesNotice: String? = nil
    ) -> SmartFormFillOutput {
        guard let data = model.resultJson.data(using: .utf8),
              let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return SmartFormFillOutput(
                diagnostics: model.diagnostics,
                isOfflineFallback: model.isOfflineFallback,
                strippedImagesNotice: strippedImagesNotice
            )
        }

        var fields: [String: HolmValue] = [:]
        if let rawFields = json["fields"] as? [String: Any] {
            for (key, value) in rawFields {
                fields[key] = holmValue(from: value)
            }
        }

        var sources: [String: SmartFormFieldSource] = [:]
        if let rawSources = json["sources"] as? [String: String] {
            for (key, raw) in rawSources {
                if let src = SmartFormFieldSource(rawValue: raw) {
                    sources[key] = src
                }
            }
        }

        var estimationNotes: [String: String] = [:]
        if let rawNotes = json["estimation_notes"] as? [String: String] {
            estimationNotes = rawNotes
        }

        var quickAdjustments: [SmartFormQuickAdjustment] = []
        if let rawAdjustments = json["quick_adjustments"] as? [[String: Any]] {
            for item in rawAdjustments {
                guard let field = item["field"] as? String,
                      let label = item["label"] as? String,
                      let rawValue = item["value"]
                else { continue }
                quickAdjustments.append(
                    SmartFormQuickAdjustment(
                        field: field,
                        label: label,
                        value: holmValue(from: rawValue)
                    )
                )
            }
        }

        let decodedDiagnostics = (json["diagnostics"] as? [String]) ?? model.diagnostics
        let offline = (json["is_offline_fallback"] as? Bool) ?? model.isOfflineFallback

        return SmartFormFillOutput(
            fields: fields,
            sources: sources,
            estimationNotes: estimationNotes,
            quickAdjustments: quickAdjustments,
            diagnostics: decodedDiagnostics,
            isOfflineFallback: offline,
            strippedImagesNotice: strippedImagesNotice
        )
    }

    public static func encodeValuesJson(_ values: [String: HolmValue]) -> String {
        var obj: [String: Any] = [:]
        for (key, value) in values {
            switch value {
            case .null:
                obj[key] = NSNull()
            case let .bool(b):
                obj[key] = b
            case let .int(i):
                obj[key] = i
            case let .float(d):
                obj[key] = d
            case let .text(s):
                obj[key] = s
            case let .timestampMs(ms):
                obj[key] = ms
            }
        }
        guard let data = try? JSONSerialization.data(withJSONObject: obj, options: [.sortedKeys]),
              let str = String(data: data, encoding: .utf8)
        else {
            return "{}"
        }
        return str
    }

    private static func holmValue(from raw: Any) -> HolmValue {
        if raw is NSNull { return .null }
        if let number = raw as? NSNumber {
            if CFGetTypeID(number) == CFBooleanGetTypeID() {
                return .bool(number.boolValue)
            }
            let doubleVal = number.doubleValue
            if doubleVal.rounded(.towardZero) == doubleVal,
               doubleVal >= Double(Int64.min),
               doubleVal <= Double(Int64.max),
               !String(describing: raw).contains(".")
            {
                return .int(number.int64Value)
            }
            return .float(doubleVal)
        }
        if let str = raw as? String {
            return .text(str)
        }
        if let data = try? JSONSerialization.data(withJSONObject: raw),
           let str = String(data: data, encoding: .utf8)
        {
            return .text(str)
        }
        return .text(String(describing: raw))
    }
}

// MARK: - Safe Persisted UI Metadata (Strictly Zero Raw Bytes / Base64)

public struct AgentUiMeta: Sendable, Equatable, Codable {
    public let attachmentIds: [String]?
    public let previewId: String?
    public let undoToken: String?
    public let routedIslandId: String?
    public let focusedNodeId: String?
    public let focusedRecordId: String?
    public let kind: String?

    public init(
        attachmentIds: [String]? = nil,
        previewId: String? = nil,
        undoToken: String? = nil,
        routedIslandId: String? = nil,
        focusedNodeId: String? = nil,
        focusedRecordId: String? = nil,
        kind: String? = nil
    ) {
        let validIds = attachmentIds?.filter { LocalMediaProcessor.isValidAttachmentId($0) }
        self.attachmentIds = (validIds?.isEmpty == false) ? validIds : nil
        self.previewId = previewId
        self.undoToken = undoToken
        self.routedIslandId = routedIslandId
        self.focusedNodeId = focusedNodeId
        self.focusedRecordId = focusedRecordId
        self.kind = kind
    }

    /// Serializes only safe reference metadata; guarantees zero base64 or `data:` image URLs.
    public func sanitizedJson() -> String? {
        guard attachmentIds != nil
            || previewId != nil
            || undoToken != nil
            || routedIslandId != nil
            || focusedNodeId != nil
            || focusedRecordId != nil
            || kind != nil
        else {
            return nil
        }
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        guard let data = try? encoder.encode(self),
              let str = String(data: data, encoding: .utf8)
        else {
            return nil
        }
        if str.contains("data:image") || str.contains("base64,") {
            return nil
        }
        return str
    }
}
