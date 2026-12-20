import Foundation

/// Deterministic scripted `LlmCompleting` implementation for the 0-Key Interactive Shaper Demo.
/// Only replaces the LLM response source; all patching, Gate 1~4 checks, Shadow Dry-Run,
/// and `diff_ir` execute through the real Rust `ShaperSessionStore`.
public struct DemoScriptedLlmClient: LlmSessionProviding, Sendable {
    public let simulatedDelay: Duration
    public let roundHint: UInt32?

    public init(
        simulatedDelay: Duration = .milliseconds(350),
        roundHint: UInt32? = nil
    ) {
        self.simulatedDelay = simulatedDelay
        self.roundHint = roundHint
    }

    public func makeSessionClient() -> any LlmCompleting {
        self
    }

    public func complete(system: String, user: String) async throws -> String {
        try Task.checkCancellation()
        if simulatedDelay > .zero {
            try await Task.sleep(for: simulatedDelay)
        }
        try Task.checkCancellation()

        if isFollowUpRound(userPrompt: user) {
            return Self.followUpLineChartPatchJson()
        }

        let hasDemoChip = user.contains("chip_demo_espresso_shot")
        return Self.initialCaffeineDemoPatchJson(replaceExistingDemoChip: hasDemoChip)
    }

    private func isFollowUpRound(userPrompt: String) -> Bool {
        if let roundHint {
            return roundHint >= 1
        }
        let lower = userPrompt.lowercased()
        return userPrompt.contains("追问")
            || userPrompt.contains("折线")
            || userPrompt.contains("历史指令")
            || lower.contains("follow_up")
            || lower.contains("follow-up")
    }

    public static func initialCaffeineDemoPatchJson(replaceExistingDemoChip: Bool) -> String {
        let chipNodeJson = """
        {
          "id": "chip_demo_espresso_shot",
          "type": "chip_item",
          "label": "+ 浓缩 (65mg)",
          "icon": "cup.and.saucer",
          "action": {
            "action": "quick_add",
            "params": {
              "drink": "浓缩咖啡",
              "mg": "65",
              "size_ml": "30"
            }
          }
        }
        """

        let chipOpJson: String
        if replaceExistingDemoChip {
            chipOpJson = """
            {
              "op": "ui.replace_node",
              "view_id": "home",
              "node_id": "chip_demo_espresso_shot",
              "new_node": \(chipNodeJson)
            }
            """
        } else {
            chipOpJson = """
            {
              "op": "ui.insert_node",
              "view_id": "home",
              "parent_id": "quick_chips",
              "slot": "children",
              "anchor": { "position": "append" },
              "node": \(chipNodeJson)
            }
            """
        }

        return """
        {
          "kind": "patch",
          "summary": "开启 250mg 低咖啡因控制模式并添加浓缩快捷打卡",
          "ops": [
            {
              "op": "state.upsert",
              "key": "daily_limit_mg",
              "spec": {
                "field_type": "number",
                "default": 250
              }
            },
            {
              "op": "ui.update_node",
              "view_id": "home",
              "node_id": "chart_last_7_days",
              "props_patch": {
                "threshold_line": {
                  "value": 250.0,
                  "label": "每日上限 250mg",
                  "tone": "warning"
                }
              }
            },
            {
              "op": "ui.update_node",
              "view_id": "home",
              "node_id": "card_today_total",
              "props_patch": {
                "subtitle": "控量上限 250 mg · {{queries.today_summary.cup_count}} 杯"
              }
            },
            \(chipOpJson)
          ]
        }
        """
    }

    public static func followUpLineChartPatchJson() -> String {
        """
        {
          "kind": "patch",
          "summary": "将近 7 日咖啡因摄入趋势切换为折线图",
          "ops": [
            {
              "op": "ui.update_node",
              "view_id": "home",
              "node_id": "chart_last_7_days",
              "props_patch": {
                "chart_type": "line",
                "tone": "warning"
              }
            }
          ]
        }
        """
    }
}
