import Foundation

// MARK: - Stall Circuit Breaker (3x Identical Consecutive Failure)

/// Tracks consecutive identical `(toolName, errorFingerprint)` failures and trips when
/// the agent makes no progress `threshold` times in a row.
public struct StallDetector: Sendable, Equatable {
    public let threshold: Int
    public private(set) var lastSignature: String?
    public private(set) var consecutiveCount: Int = 0

    public init(threshold: Int = 3) {
        self.threshold = max(1, threshold)
    }

    public mutating func recordSuccess() {
        lastSignature = nil
        consecutiveCount = 0
    }

    /// Records a tool or protocol failure. Returns `true` when the stall circuit breaker trips.
    @discardableResult
    public mutating func recordFailure(
        toolName: String,
        errorCode: String?,
        payloadJson: String
    ) -> Bool {
        let fingerprint = Self.errorFingerprint(errorCode: errorCode, payloadJson: payloadJson)
        let signature = "\(toolName)::\(fingerprint)"
        if lastSignature == signature {
            consecutiveCount += 1
        } else {
            lastSignature = signature
            consecutiveCount = 1
        }
        return consecutiveCount >= threshold
    }

    /// Computes a stable normalized fingerprint for error payloads.
    public static func errorFingerprint(errorCode: String?, payloadJson: String) -> String {
        if let code = errorCode?.trimmingCharacters(in: .whitespacesAndNewlines), !code.isEmpty {
            let detail = extractErrorMessage(from: payloadJson)
            if !detail.isEmpty {
                return "\(code)|\(normalizeText(detail))"
            }
            return code
        }
        let detail = extractErrorMessage(from: payloadJson)
        return normalizeText(detail.isEmpty ? payloadJson : detail)
    }

    private static func extractErrorMessage(from payloadJson: String) -> String {
        guard let data = payloadJson.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return payloadJson
        }
        if let msg = obj["error"] as? String { return msg }
        if let msg = obj["message"] as? String { return msg }
        if let errs = obj["diagnostics"] as? [String], !errs.isEmpty {
            return errs.joined(separator: ";")
        }
        return payloadJson
    }

    private static func normalizeText(_ raw: String) -> String {
        let collapsed = raw
            .lowercased()
            .split(whereSeparator: { $0.isWhitespace })
            .joined(separator: " ")
        return String(collapsed.prefix(160))
    }
}

// MARK: - 60% Context Window Auto-Compaction (Zero Cloud Cost)

public struct CompactionResult: Sendable, Equatable {
    public let messages: [AgentChatMessage]
    public let didCompact: Bool
    public let savedTokens: Int

    public init(messages: [AgentChatMessage], didCompact: Bool, savedTokens: Int) {
        self.messages = messages
        self.didCompact = didCompact
        self.savedTokens = savedTokens
    }
}

public enum AgentContextCompactor {
    public static let triggerRatio: Double = 0.60
    public static let defaultKeepRecentCount: Int = 6
    public static let largeToolPayloadChars: Int = 180

    /// Conservative token estimate matching Rust's heuristic (CJK ~1.5 chars/token, ASCII ~4 chars/token).
    public static func estimateTokens(_ text: String) -> Int {
        guard !text.isEmpty else { return 0 }
        var asciiChars = 0
        var nonAsciiChars = 0
        for scalar in text.unicodeScalars {
            if scalar.isASCII {
                asciiChars += 1
            } else {
                nonAsciiChars += 1
            }
        }
        let asciiEst = (asciiChars + 3) / 4
        let cjkEst = (nonAsciiChars * 2 + 2) / 3
        return max(1, asciiEst + cjkEst)
    }

    public static func estimateTokens(systemPrompt: String, messages: [AgentChatMessage]) -> Int {
        var total = estimateTokens(systemPrompt)
        for msg in messages {
            total += 4 // role/message framing overhead
            total += estimateTokens(msg.contentText)
            for tc in msg.toolCalls {
                total += estimateTokens(tc.name) + estimateTokens(tc.argsJson) + 4
            }
            if msg.imageDataUrl != nil {
                total += 512 // conservative image token placeholder
            }
        }
        return total
    }

    /// Folds oversized older `role == .tool` payloads into concise one-line summaries when
    /// estimated tokens exceed `60%` of `contextWindowTokens`, strictly preserving
    /// `assistant(tool_calls)` <-> `tool(tool_call_id)` pairing so providers never reject HTTP 400.
    public static func compact(
        systemPrompt: String,
        messages: [AgentChatMessage],
        contextWindowTokens: Int,
        keepRecentCount: Int = defaultKeepRecentCount
    ) -> CompactionResult {
        let budget = max(256, Int(Double(contextWindowTokens) * triggerRatio))
        let beforeTokens = estimateTokens(systemPrompt: systemPrompt, messages: messages)
        guard beforeTokens > budget, messages.count > keepRecentCount else {
            return CompactionResult(messages: messages, didCompact: false, savedTokens: 0)
        }

        // Choose safe cut index that keeps at least `keepRecentCount` trailing messages and
        // never splits an assistant tool_calls message from its following tool response messages.
        var cutIndex = max(0, messages.count - keepRecentCount)
        while cutIndex > 0 && messages[cutIndex].role == .tool {
            cutIndex -= 1
        }
        if cutIndex == 0 {
            return CompactionResult(messages: messages, didCompact: false, savedTokens: 0)
        }

        var compacted = messages
        var modified = false

        for idx in 0..<cutIndex {
            let msg = compacted[idx]
            if msg.role == .tool, msg.contentText.count > largeToolPayloadChars {
                let summary = foldToolPayload(toolName: msg.toolName, payload: msg.contentText)
                compacted[idx] = AgentChatMessage(
                    role: .tool,
                    contentText: summary,
                    toolCalls: msg.toolCalls,
                    toolCallId: msg.toolCallId,
                    toolName: msg.toolName,
                    imageDataUrl: nil
                )
                modified = true
            } else if msg.imageDataUrl != nil {
                // Drop old inline base64 images from earlier compacted turns.
                compacted[idx] = msg.withoutImage()
                modified = true
            }
        }

        guard modified else {
            return CompactionResult(messages: messages, didCompact: false, savedTokens: 0)
        }
        let afterTokens = estimateTokens(systemPrompt: systemPrompt, messages: compacted)
        return CompactionResult(
            messages: compacted,
            didCompact: true,
            savedTokens: max(0, beforeTokens - afterTokens)
        )
    }

    private static func foldToolPayload(toolName: String?, payload: String) -> String {
        let trimmed = payload.trimmingCharacters(in: .whitespacesAndNewlines)
        let label = toolName ?? "step"
        if let data = trimmed.data(using: .utf8),
           let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        {
            if let ok = obj["ok"] as? Bool {
                if let count = obj["count"] as? Int {
                    return "{\"compacted\":true,\"source\":\"\(label)\",\"ok\":\(ok),\"count\":\(count)}"
                }
                if let previewId = obj["preview_id"] as? String {
                    return "{\"compacted\":true,\"source\":\"\(label)\",\"ok\":\(ok),\"preview_id\":\"\(previewId)\"}"
                }
                return "{\"compacted\":true,\"source\":\"\(label)\",\"ok\":\(ok)}"
            }
        }
        let preview = String(trimmed.prefix(80)).replacingOccurrences(of: "\n", with: " ")
        return "{\"compacted\":true,\"source\":\"\(label)\",\"summary\":\"\(escapeJson(preview))…\"}"
    }

    private static func escapeJson(_ raw: String) -> String {
        raw
            .replacingOccurrences(of: "\\", with: "\\\\")
            .replacingOccurrences(of: "\"", with: "\\\"")
    }
}

// MARK: - JSON Protocol Fallback Codec (Design v3 P1-7)

public enum JsonProtocolParseResult: Sendable, Equatable {
    case toolCalls([AgentToolCall])
    case final(reply: String)
    case plainText(String)
    case invalid(reason: String)
}

public enum JsonProtocolCodec {
    public static let maxCallsPerTurn: Int = 5

    public static func looksLikeJsonEnvelope(_ text: String) -> Bool {
        guard let candidate = extractJsonObjectString(from: text) else { return false }
        return candidate.contains("\"action\"") && (
            candidate.contains("\"tool_call\"")
            || candidate.contains("\"tool_calls\"")
            || candidate.contains("\"final\"")
        )
    }

    public static func parse(_ rawText: String) -> JsonProtocolParseResult {
        let trimmed = rawText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return .plainText("")
        }
        guard let jsonStr = extractJsonObjectString(from: trimmed) else {
            return .plainText(trimmed)
        }
        guard let data = jsonStr.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            if jsonStr.contains("\"action\"") || trimmed.hasPrefix("{") || trimmed.contains("```json") {
                return .invalid(reason: "JSON envelope could not be parsed")
            }
            return .plainText(trimmed)
        }

        guard let action = obj["action"] as? String else {
            return .plainText(trimmed)
        }

        switch action {
        case "final":
            let reply = (obj["reply"] as? String) ?? (obj["text"] as? String) ?? ""
            return .final(reply: reply)

        case "tool_call":
            guard let tool = (obj["tool"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines),
                  !tool.isEmpty
            else {
                return .invalid(reason: "tool_call missing 'tool' name")
            }
            let id = (obj["id"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
            let argsObj = obj["args"] ?? [:]
            guard let argsJson = stringifyJson(argsObj) else {
                return .invalid(reason: "tool_call 'args' could not be serialized")
            }
            return .toolCalls([
                AgentToolCall(
                    id: (id?.isEmpty == false) ? id! : "json_call_0",
                    name: tool,
                    argsJson: argsJson
                ),
            ])

        case "tool_calls":
            guard let callsArr = obj["calls"] as? [[String: Any]], !callsArr.isEmpty else {
                return .invalid(reason: "tool_calls missing non-empty 'calls' array")
            }
            var parsed: [AgentToolCall] = []
            for (idx, item) in callsArr.prefix(maxCallsPerTurn).enumerated() {
                guard let tool = (item["tool"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines),
                      !tool.isEmpty
                else {
                    return .invalid(reason: "tool_calls[\(idx)] missing 'tool' name")
                }
                let id = (item["id"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
                let argsObj = item["args"] ?? [:]
                guard let argsJson = stringifyJson(argsObj) else {
                    return .invalid(reason: "tool_calls[\(idx)] invalid 'args'")
                }
                parsed.append(
                    AgentToolCall(
                        id: (id?.isEmpty == false) ? id! : "json_call_\(idx)",
                        name: tool,
                        argsJson: argsJson
                    )
                )
            }
            return .toolCalls(parsed)

        default:
            return .invalid(reason: "unknown JSON action '\(action)'")
        }
    }

    public static func formatToolResult(
        callId: String,
        toolName: String,
        ok: Bool,
        payloadJson: String
    ) -> String {
        "[TOOL_RESULT call_id=\"\(callId)\" name=\"\(toolName)\" ok=\(ok)]\n\(payloadJson)"
    }

    public static func correctionPrompt(reason: String, executedWriteCalls: [String]) -> String {
        var note = "上一条输出格式无效（\(reason)）。请仅输出合法 JSON 信封：{\"action\":\"tool_call\",\"tool\":\"...\",\"args\":{...}}、{\"action\":\"tool_calls\",\"calls\":[...]} 或 {\"action\":\"final\",\"reply\":\"...\"}。"
        if !executedWriteCalls.isEmpty {
            note += "注意：以下写入操作已经执行完成，严禁重复调用：\(executedWriteCalls.joined(separator: ", "))。"
        }
        return note
    }

    public static func callSignature(toolName: String, argsJson: String) -> String {
        let compactArgs = argsJson
            .split(whereSeparator: { $0.isWhitespace })
            .joined()
        return "\(toolName)::\(compactArgs)"
    }

    private static func extractJsonObjectString(from text: String) -> String? {
        if let fencedStart = text.range(of: "```json") {
            let after = text[fencedStart.upperBound...]
            if let fencedEnd = after.range(of: "```") {
                return after[..<fencedEnd.lowerBound].trimmingCharacters(in: .whitespacesAndNewlines)
            }
        }
        if let fencedStart = text.range(of: "```") {
            let after = text[fencedStart.upperBound...]
            if let fencedEnd = after.range(of: "```") {
                let candidate = after[..<fencedEnd.lowerBound].trimmingCharacters(in: .whitespacesAndNewlines)
                if candidate.hasPrefix("{") {
                    return candidate
                }
            }
        }
        guard let firstBrace = text.firstIndex(of: "{"),
              let lastBrace = text.lastIndex(of: "}"),
              firstBrace <= lastBrace
        else {
            return nil
        }
        return String(text[firstBrace...lastBrace])
    }

    private static func stringifyJson(_ obj: Any) -> String? {
        if let str = obj as? String {
            return str
        }
        guard JSONSerialization.isValidJSONObject(obj),
              let data = try? JSONSerialization.data(withJSONObject: obj, options: [.sortedKeys]),
              let str = String(data: data, encoding: .utf8)
        else {
            return nil
        }
        return str
    }
}

// MARK: - Streaming Tool Call Delta Accumulator

public struct ToolCallDeltaAccumulator: Sendable {
    private struct Slot: Sendable {
        var id: String
        var name: String
        var argsBuffer: String
    }

    private var slots: [Slot] = []
    private var idToSlotIndex: [String: Int] = [:]

    public init() {}

    public mutating func ingest(_ deltas: [AgentToolCall]) {
        for delta in deltas {
            // Decode Anthropic `idx_N:real_id` markers so subsequent `idx_N` deltas match the exact slot (P1-3).
            let (explicitIndex, realId) = Self.parseIndexedId(delta.id)
            let key = explicitIndex.map { "idx_\($0)" } ?? realId
            if let idx = resolveSlotIndex(for: realId, indexedKey: key, explicitIndex: explicitIndex, name: delta.name) {
                if !realId.isEmpty, !realId.hasPrefix("idx_"), slots[idx].id.hasPrefix("idx_") {
                    idToSlotIndex[realId] = idx
                    slots[idx].id = realId
                }
                if let explicitIndex {
                    idToSlotIndex["idx_\(explicitIndex)"] = idx
                }
                if !delta.name.isEmpty {
                    slots[idx].name = delta.name
                }
                if !delta.argsJson.isEmpty {
                    slots[idx].argsBuffer.append(delta.argsJson)
                }
            } else {
                let newIndex = slots.count
                let resolvedId = !realId.isEmpty ? realId : (key.isEmpty ? "call_\(newIndex)" : key)
                slots.append(Slot(id: resolvedId, name: delta.name, argsBuffer: delta.argsJson))
                idToSlotIndex[resolvedId] = newIndex
                if let explicitIndex {
                    idToSlotIndex["idx_\(explicitIndex)"] = newIndex
                } else {
                    idToSlotIndex["idx_\(newIndex)"] = newIndex
                }
            }
        }
    }

    public func finalizedCalls() -> [AgentToolCall] {
        slots.compactMap { slot in
            guard !slot.name.isEmpty else { return nil }
            let trimmedArgs = slot.argsBuffer.trimmingCharacters(in: .whitespacesAndNewlines)
            return AgentToolCall(
                id: slot.id,
                name: slot.name,
                argsJson: trimmedArgs.isEmpty ? "{}" : trimmedArgs
            )
        }
    }

    private static func parseIndexedId(_ raw: String) -> (Int?, String) {
        guard raw.hasPrefix("idx_") else { return (nil, raw) }
        let rest = raw.dropFirst(4)
        if let colon = rest.firstIndex(of: ":") {
            let numPart = rest[..<colon]
            let idPart = String(rest[rest.index(after: colon)...])
            return (Int(numPart), idPart)
        }
        return (Int(rest), "")
    }

    private func resolveSlotIndex(
        for realId: String,
        indexedKey: String,
        explicitIndex: Int?,
        name: String
    ) -> Int? {
        if !realId.isEmpty, let idx = idToSlotIndex[realId] {
            return idx
        }
        if !indexedKey.isEmpty, let idx = idToSlotIndex[indexedKey] {
            return idx
        }
        if explicitIndex == nil, name.isEmpty, realId.isEmpty, !slots.isEmpty {
            return slots.count - 1
        }
        return nil
    }
}
