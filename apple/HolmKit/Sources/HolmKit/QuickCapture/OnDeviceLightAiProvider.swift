import Foundation

#if canImport(FoundationModels)
import FoundationModels
#endif

/// Configurable fallback generator chaining Apple FoundationModels -> active ModelHub LLM.
public struct HybridQuickCaptureAiGenerator: OnDeviceTextGenerating, Sendable {
    private let primary: any OnDeviceTextGenerating
    private let fallbackLlm: (any LlmCompleting)?
    private let fallbackAvailable: Bool

    public init(
        primary: any OnDeviceTextGenerating = SystemFoundationModelsGenerator(),
        fallbackLlm: (any LlmCompleting)? = nil,
        fallbackAvailable: Bool = false
    ) {
        self.primary = primary
        self.fallbackLlm = fallbackLlm
        self.fallbackAvailable = fallbackAvailable
    }

    public func currentStatus() -> OnDeviceLightAiStatus {
        let primaryStatus = primary.currentStatus()
        if primaryStatus.isAvailable {
            return primaryStatus
        }
        if fallbackAvailable && fallbackLlm != nil {
            return .available
        }
        return primaryStatus
    }

    public func generateJsonDraft(instructions: String, prompt: String) async throws -> String {
        if primary.currentStatus().isAvailable {
            do {
                return try await primary.generateJsonDraft(instructions: instructions, prompt: prompt)
            } catch is CancellationError {
                throw CancellationError()
            } catch {
                try Task.checkCancellation()
                if fallbackAvailable, let fallbackLlm {
                    return try await fallbackLlm.complete(system: instructions, user: prompt)
                }
                throw error
            }
        }
        if fallbackAvailable, let fallbackLlm {
            try Task.checkCancellation()
            return try await fallbackLlm.complete(system: instructions, user: prompt)
        }
        throw OnDeviceLightAiError.modelUnavailable
    }
}

/// Availability state reported by `OnDeviceLightAiProvider`.
public enum OnDeviceLightAiStatus: Sendable, Equatable {
    case available
    case disabled
    case unavailableFramework
    case unavailableOSVersion
    case unavailableModel(reason: String)

    public var isAvailable: Bool {
        if case .available = self { return true }
        return false
    }
}

/// Outcome returned after combining the deterministic Rust engine with optional on-device AI enhancement.
public struct QuickCaptureResolution: Sendable, Equatable {
    public let draft: QuickCaptureDraft
    public let validation: QuickCaptureValidationResult?
    public let usedOnDeviceAi: Bool
    public let fallbackReason: String?

    public init(
        draft: QuickCaptureDraft,
        validation: QuickCaptureValidationResult?,
        usedOnDeviceAi: Bool,
        fallbackReason: String? = nil
    ) {
        self.draft = draft
        self.validation = validation
        self.usedOnDeviceAi = usedOnDeviceAi
        self.fallbackReason = fallbackReason
    }
}

/// Testable seam around Apple `FoundationModels` so unit tests can verify fallback, timeout,
/// and Rust-validator rejection deterministically across every macOS/iOS SDK version.
public protocol OnDeviceTextGenerating: Sendable {
    func currentStatus() -> OnDeviceLightAiStatus
    func generateJsonDraft(instructions: String, prompt: String) async throws -> String
}

/// Default adapter guarded by `#if canImport(FoundationModels)` and `@available(macOS 26, iOS 26, *)`.
/// Compiles cleanly with zero warnings on older Xcode SDKs and gracefully reports unavailability.
public struct SystemFoundationModelsGenerator: OnDeviceTextGenerating, Sendable {
    public init() {}

    public func currentStatus() -> OnDeviceLightAiStatus {
        #if canImport(FoundationModels)
        if #available(macOS 26.0, iOS 26.0, *) {
            switch SystemLanguageModel.default.availability {
            case .available:
                return .available
            case let .unavailable(reason):
                switch reason {
                case .deviceNotEligible:
                    return .unavailableModel(reason: "device_not_eligible")
                case .appleIntelligenceNotEnabled:
                    return .unavailableModel(reason: "not_enabled")
                case .modelNotReady:
                    return .unavailableModel(reason: "model_not_ready")
                @unknown default:
                    return .unavailableModel(reason: "unknown")
                }
            }
        } else {
            return .unavailableOSVersion
        }
        #else
        return .unavailableFramework
        #endif
    }

    public func generateJsonDraft(instructions: String, prompt: String) async throws -> String {
        #if canImport(FoundationModels)
        if #available(macOS 26.0, iOS 26.0, *) {
            guard case .available = SystemLanguageModel.default.availability else {
                throw OnDeviceLightAiError.modelUnavailable
            }
            let session = LanguageModelSession(instructions: instructions)
            let response = try await session.respond(to: prompt)
            return response.content
        } else {
            throw OnDeviceLightAiError.unsupportedOS
        }
        #else
        throw OnDeviceLightAiError.frameworkUnavailable
        #endif
    }
}

public enum OnDeviceLightAiError: Error, Sendable, Equatable {
    case frameworkUnavailable
    case unsupportedOS
    case modelUnavailable
    case timedOut
    case invalidJson
}

/// Dual-track quick-capture coordinator:
/// 1. Always runs the zero-latency deterministic Rust engine first (`parseQuickCapture`).
/// 2. When enabled, Apple Intelligence is available, AND the deterministic draft is ambiguous
///    (low confidence or missing required fields), asks `FoundationModels` for a structured JSON draft
///    containing ONLY field names/types + the single input line (zero real records).
/// 3. **Every** AI output is strictly verified via Rust `validateQuickCaptureDraft`; any error,
///    timeout (`> 1.5s`), or validation rejection silently falls back to the deterministic draft.
public struct OnDeviceLightAiProvider: Sendable {
    public let isEnabled: Bool
    public let timeout: Duration
    private let generator: any OnDeviceTextGenerating

    public init(
        isEnabled: Bool = true,
        timeout: Duration = QuickCaptureConstants.defaultOnDeviceAiTimeout,
        generator: any OnDeviceTextGenerating = SystemFoundationModelsGenerator()
    ) {
        self.isEnabled = isEnabled
        self.timeout = timeout
        self.generator = generator
    }

    public var status: OnDeviceLightAiStatus {
        guard isEnabled else { return .disabled }
        return generator.currentStatus()
    }

    /// Resolves a single-line quick capture into a validated draft with seamless fallback.
    public func resolve(
        engine: any QuickCaptureEngineProtocol,
        islandId: String,
        entity: String,
        inputText: String,
        fieldHints: [QuickCaptureFieldHint],
        nowMs: Int64,
        tzOffsetSecs: Int32,
        forceAiEnhancement: Bool = false
    ) async throws -> QuickCaptureResolution {
        let baseDraft = try await engine.parseQuickCapture(
            islandId: islandId,
            entity: entity,
            inputText: inputText,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
        let baseValidation = try? await engine.validateQuickCaptureDraft(
            islandId: islandId,
            entity: entity,
            draftFields: baseDraft.fields,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )

        let trimmed = inputText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return QuickCaptureResolution(
                draft: baseDraft,
                validation: baseValidation,
                usedOnDeviceAi: false,
                fallbackReason: "empty_input"
            )
        }

        // Skip on-device AI when deterministic parser already produced a high-confidence valid draft.
        let needsEnhancement = forceAiEnhancement
            || !baseDraft.missingRequired.isEmpty
            || baseDraft.isLowConfidence
            || baseValidation?.valid == false
        guard needsEnhancement else {
            return QuickCaptureResolution(
                draft: baseDraft,
                validation: baseValidation,
                usedOnDeviceAi: false,
                fallbackReason: nil
            )
        }

        guard isEnabled else {
            return QuickCaptureResolution(
                draft: baseDraft,
                validation: baseValidation,
                usedOnDeviceAi: false,
                fallbackReason: "disabled"
            )
        }

        let currentStatus = generator.currentStatus()
        guard currentStatus.isAvailable else {
            return QuickCaptureResolution(
                draft: baseDraft,
                validation: baseValidation,
                usedOnDeviceAi: false,
                fallbackReason: "unavailable"
            )
        }

        let instructions = Self.buildInstructions(entity: entity, fieldHints: fieldHints)
        let rawJson: String
        do {
            rawJson = try await Self.runWithTimeout(timeout: timeout) { [generator] in
                try await generator.generateJsonDraft(instructions: instructions, prompt: trimmed)
            }
        } catch is OnDeviceLightAiError {
            return QuickCaptureResolution(
                draft: baseDraft,
                validation: baseValidation,
                usedOnDeviceAi: false,
                fallbackReason: "ai_timeout_or_unavailable"
            )
        } catch {
            return QuickCaptureResolution(
                draft: baseDraft,
                validation: baseValidation,
                usedOnDeviceAi: false,
                fallbackReason: "ai_error"
            )
        }

        guard let parsedFields = Self.decodeUntrustedFields(from: rawJson) else {
            return QuickCaptureResolution(
                draft: baseDraft,
                validation: baseValidation,
                usedOnDeviceAi: false,
                fallbackReason: "invalid_ai_json"
            )
        }

        // Mandatory Rust gate: AI output is strictly untrusted until validated.
        let aiValidation = try await engine.validateQuickCaptureDraft(
            islandId: islandId,
            entity: entity,
            draftFields: parsedFields,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
        guard aiValidation.valid else {
            return QuickCaptureResolution(
                draft: baseDraft,
                validation: baseValidation,
                usedOnDeviceAi: false,
                fallbackReason: "validation_rejected"
            )
        }

        let tokens = aiValidation.sanitizedFields.keys.sorted().map { key in
            QuickCaptureTokenMatch(
                field: key,
                matchedText: aiValidation.sanitizedFields[key]?.stringValue ?? "",
                unitHint: "ai",
                confidence: 0.88
            )
        }
        let enhancedDraft = QuickCaptureDraft(
            entity: entity,
            rawInput: trimmed,
            fields: aiValidation.sanitizedFields,
            fieldLabels: baseDraft.fieldLabels,
            fieldLabelsEn: baseDraft.fieldLabelsEn,
            matchedTokens: tokens,
            confidence: 0.88,
            missingRequired: [],
            warnings: [],
            source: .onDeviceAi,
            latencyUs: baseDraft.latencyUs
        )
        return QuickCaptureResolution(
            draft: enhancedDraft,
            validation: aiValidation,
            usedOnDeviceAi: true,
            fallbackReason: nil
        )
    }

    /// Optionally polishes a local QA answer using ONLY strictly sanitized aggregate numbers
    /// and enum labels (never raw notes, record bodies, `_id`, or 64-hex attachment IDs).
    public func polishLocalQaAnswer(
        answer: LocalQaAnswer,
        isEnglish: Bool
    ) async -> String? {
        guard isEnabled, generator.currentStatus().isAvailable else {
            return nil
        }
        let sanitized = TalkPolishPayload.sanitized(from: answer, isEnglish: isEnglish)
        let instructions = isEnglish
            ? "Rewrite the provided aggregated summary JSON into one warm, concise sentence without inventing numbers."
            : "请将给定的脱敏汇总统计数据改写为一句自然、简洁的中文结论，不要编造任何数字。"
        let prompt = sanitized.jsonString()
        do {
            let output = try await Self.runWithTimeout(timeout: timeout) { [generator] in
                try await generator.generateJsonDraft(instructions: instructions, prompt: prompt)
            }
            let trimmed = output.trimmingCharacters(in: .whitespacesAndNewlines)
            return trimmed.isEmpty ? nil : trimmed
        } catch {
            return nil
        }
    }

    static func buildInstructions(entity: String, fieldHints: [QuickCaptureFieldHint]) -> String {
        let lines = fieldHints.map { hint in
            let req = hint.required ? "required" : "optional"
            let enums = hint.enumValues.isEmpty ? "" : " allowed=[\(hint.enumValues.joined(separator: ","))]"
            return "- \(hint.name) (\(hint.typeName), \(req))\(enums)"
        }.joined(separator: "\n")
        return """
        Extract one record for entity "\(entity)" from the user's short note.
        Return ONLY a flat JSON object mapping field names to scalar values (string, number, or boolean).
        Do not invent fields outside the list below. Do not include markdown fences.
        Fields:
        \(lines)
        """
    }

    static func decodeUntrustedFields(from rawResponse: String) -> [String: HolmValue]? {
        var cleaned = rawResponse.trimmingCharacters(in: .whitespacesAndNewlines)
        if cleaned.hasPrefix("```") {
            let lines = cleaned.components(separatedBy: .newlines)
            let bodyLines = lines.dropFirst().drop { $0.trimmingCharacters(in: .whitespaces) == "```" }
            let trimmedLines = bodyLines.reversed().drop { $0.trimmingCharacters(in: .whitespaces) == "```" }.reversed()
            cleaned = trimmedLines.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
        }
        guard let data = cleaned.data(using: .utf8),
              let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            return nil
        }
        var out: [String: HolmValue] = [:]
        for (key, value) in object {
            if let str = value as? String {
                out[key] = .text(str)
            } else if let num = value as? NSNumber {
                if CFGetTypeID(num) == CFBooleanGetTypeID() {
                    out[key] = .bool(num.boolValue)
                } else {
                    let doubleVal = num.doubleValue
                    guard doubleVal.isFinite else { return nil }
                    if doubleVal.rounded() == doubleVal,
                       doubleVal >= Double(Int64.min),
                       doubleVal <= Double(Int64.max) {
                        out[key] = .int(num.int64Value)
                    } else {
                        out[key] = .float(doubleVal)
                    }
                }
            } else if value is NSNull {
                out[key] = .null
            }
        }
        return out.isEmpty ? nil : out
    }

    private static func runWithTimeout<T: Sendable>(
        timeout: Duration,
        operation: @escaping @Sendable () async throws -> T
    ) async throws -> T {
        try await withThrowingTaskGroup(of: T.self) { group in
            group.addTask {
                try await operation()
            }
            group.addTask {
                try await Task.sleep(for: timeout)
                throw OnDeviceLightAiError.timedOut
            }
            guard let first = try await group.next() else {
                throw OnDeviceLightAiError.timedOut
            }
            group.cancelAll()
            return first
        }
    }
}
