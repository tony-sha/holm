import Foundation

// MARK: - Quick Capture Core Models (Mirror crates/holm-ffi/src/quick_capture.rs)

/// Shared WS-E constants enforcing v0.4.0 UX invariants.
public enum QuickCaptureConstants {
    /// Unified undo toast duration for quick-capture saves across Apple & Android (4.0s).
    public static let undoToastDuration: Duration = .seconds(4.0)
    /// Default timeout before Apple Foundation Models falls back to the deterministic Rust engine.
    public static let defaultOnDeviceAiTimeout: Duration = .milliseconds(1500)
    /// Debounce interval for live preview parsing while typing (IME-safe).
    public static let previewDebounceDuration: Duration = .milliseconds(120)
    /// Maximum Unicode characters sent for quick-capture parsing.
    public static let maxInputCharacters: Int = 1024
    /// Confidence threshold below which the UI gently recommends reviewing fields before saving.
    public static let lowConfidenceThreshold: Double = 0.65
}

/// Origin of a quick-capture field draft.
public enum QuickCaptureSource: String, Sendable, Equatable, Hashable, Codable {
    case deterministic
    case onDeviceAi = "on_device_ai"

    public func badgeTitle(isEnglish: Bool = HolmKitL10n.isEnglish()) -> String {
        switch self {
        case .deterministic:
            return isEnglish ? "Instant Offline" : "离线秒析"
        case .onDeviceAi:
            return isEnglish ? "On-Device AI" : "本机智能"
        }
    }
}

/// Explanation for a single field extracted from natural-language input.
public struct QuickCaptureTokenMatch: Sendable, Equatable, Hashable, Codable, Identifiable {
    public var id: String { "\(field)#\(matchedText)" }
    public let field: String
    public let matchedText: String
    public let unitHint: String?
    public let confidence: Double

    public init(
        field: String,
        matchedText: String,
        unitHint: String? = nil,
        confidence: Double
    ) {
        self.field = field
        self.matchedText = matchedText
        self.unitHint = unitHint
        self.confidence = confidence
    }
}

/// Structured draft extracted from a single line of Chinese or English text.
public struct QuickCaptureDraft: Sendable, Equatable {
    public let entity: String
    public let rawInput: String
    public let fields: [String: HolmValue]
    public let matchedTokens: [QuickCaptureTokenMatch]
    public let confidence: Double
    public let missingRequired: [String]
    public let warnings: [String]
    public let source: QuickCaptureSource
    public let latencyUs: UInt64

    public init(
        entity: String,
        rawInput: String,
        fields: [String: HolmValue],
        matchedTokens: [QuickCaptureTokenMatch] = [],
        confidence: Double,
        missingRequired: [String] = [],
        warnings: [String] = [],
        source: QuickCaptureSource = .deterministic,
        latencyUs: UInt64 = 0
    ) {
        self.entity = entity
        self.rawInput = rawInput
        self.fields = fields
        self.matchedTokens = matchedTokens
        self.confidence = confidence
        self.missingRequired = missingRequired
        self.warnings = warnings
        self.source = source
        self.latencyUs = latencyUs
    }

    public var isReadyToSave: Bool {
        missingRequired.isEmpty && !fields.isEmpty
    }

    public var isLowConfidence: Bool {
        confidence < QuickCaptureConstants.lowConfidenceThreshold
    }
}

/// Validation outcome returned by the Rust `validate_quick_capture_draft` FFI contract.
public struct QuickCaptureValidationResult: Sendable, Equatable {
    public let entity: String
    public let valid: Bool
    public let sanitizedFields: [String: HolmValue]
    public let fieldErrors: [String: String]
    public let missingRequired: [String]
    public let defaultedFields: [String]

    public init(
        entity: String,
        valid: Bool,
        sanitizedFields: [String: HolmValue],
        fieldErrors: [String: String] = [:],
        missingRequired: [String] = [],
        defaultedFields: [String] = []
    ) {
        self.entity = entity
        self.valid = valid
        self.sanitizedFields = sanitizedFields
        self.fieldErrors = fieldErrors
        self.missingRequired = missingRequired
        self.defaultedFields = defaultedFields
    }
}

/// Memory category mirroring `FfiOfflineMemoryCategory`.
public enum OfflineMemoryCategory: String, Sendable, Equatable, Hashable, Codable {
    case styleLayout = "style_layout"
    case unitThreshold = "unit_threshold"
    case favoriteInstruction = "favorite_instruction"
}

/// Read-only preference suggestion mined on-device from recent records.
/// Never persisted without explicit user confirmation.
public struct OfflineMemoryCandidate: Sendable, Equatable, Identifiable {
    public var id: String { keySlug }
    public let category: OfflineMemoryCategory
    public let keySlug: String
    public let contentZh: String
    public let contentEn: String
    public let reasonZh: String
    public let reasonEn: String
    public let evidenceCount: UInt32
    public let confidence: Double

    public init(
        category: OfflineMemoryCategory,
        keySlug: String,
        contentZh: String,
        contentEn: String,
        reasonZh: String,
        reasonEn: String,
        evidenceCount: UInt32,
        confidence: Double
    ) {
        self.category = category
        self.keySlug = keySlug
        self.contentZh = contentZh
        self.contentEn = contentEn
        self.reasonZh = reasonZh
        self.reasonEn = reasonEn
        self.evidenceCount = evidenceCount
        self.confidence = confidence
    }

    public func localizedContent(isEnglish: Bool = HolmKitL10n.isEnglish()) -> String {
        isEnglish ? contentEn : contentZh
    }

    public func localizedReason(isEnglish: Bool = HolmKitL10n.isEnglish()) -> String {
        isEnglish ? reasonEn : reasonZh
    }
}

/// Minimal field description shared with on-device Foundation Models prompts (zero real records).
public struct QuickCaptureFieldHint: Sendable, Equatable, Hashable {
    public let name: String
    public let typeName: String
    public let required: Bool
    public let enumValues: [String]
    public let displayLabel: String?

    public init(
        name: String,
        typeName: String,
        required: Bool,
        enumValues: [String] = [],
        displayLabel: String? = nil
    ) {
        self.name = name
        self.typeName = typeName
        self.required = required
        self.enumValues = enumValues
        self.displayLabel = displayLabel
    }
}

/// Plain-language undo toast descriptor handed to `IslandStore.showToast` after saving a quick capture.
public struct QuickCaptureUndoToastRequest: Sendable, Equatable {
    public let message: String
    public let actionLabel: String
    public let duration: Duration

    public init(
        message: String,
        actionLabel: String,
        duration: Duration = QuickCaptureConstants.undoToastDuration
    ) {
        self.message = message
        self.actionLabel = actionLabel
        self.duration = duration
    }

    public static func saved(
        summary: String,
        isEnglish: Bool = HolmKitL10n.isEnglish()
    ) -> QuickCaptureUndoToastRequest {
        let message = isEnglish ? "Saved · \(summary)" : "已记录 · \(summary)"
        let undoLabel = isEnglish ? "Undo" : "撤回"
        return QuickCaptureUndoToastRequest(
            message: message,
            actionLabel: undoLabel,
            duration: QuickCaptureConstants.undoToastDuration
        )
    }
}

/// Clean seam decoupling QuickCapture UI & `OnDeviceLightAiProvider` from `HolmEngineClient`
/// until Integrator wires the generated UniFFI bindings.
public protocol QuickCaptureEngineProtocol: Sendable {
    func parseQuickCapture(
        islandId: String,
        entity: String,
        inputText: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> QuickCaptureDraft

    func validateQuickCaptureDraft(
        islandId: String,
        entity: String,
        draftFields: [String: HolmValue],
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> QuickCaptureValidationResult
}

/// Bilingual plain-language UI copy (zero technical jargon).
public enum QuickCaptureCopy {
    public static func placeholder(isEnglish: Bool) -> String {
        isEnglish
            ? "Quick log, e.g. Iced latte 120mg or Lunch $12"
            : "快速记一笔，如：冰美式 32 元 或 跑步 5 公里"
    }

    public static func saveButton(isEnglish: Bool) -> String {
        isEnglish ? "Save" : "记下"
    }

    public static func missingHint(fields: [String], isEnglish: Bool) -> String {
        let joined = fields.joined(separator: isEnglish ? ", " : "、")
        return isEnglish ? "Still needs: \(joined)" : "还差必填项：\(joined)"
    }

    public static func lowConfidenceHint(isEnglish: Bool) -> String {
        isEnglish ? "Please double-check before saving" : "识别不太确定，建议确认后保存"
    }

    public static func offlineBadge(isEnglish: Bool) -> String {
        isEnglish ? "0 Key · Offline" : "零密钥 · 离线"
    }

    public static func editFullForm(isEnglish: Bool) -> String {
        isEnglish ? "Review in Form" : "去表单细改"
    }
}
