#if os(macOS)
import AppKit
import HolmKit
import SwiftUI

/// Calm, dismissible first-minute welcome card rendered on macOS when the user has not
/// dismissed it and no resolved or external MCP panel request has been observed yet.
///
/// Uses Nordic warm porcelain + deep pine green craft, zero engineering jargon,
/// 1-click CLI copy pills, and an in-process "Try a Live Panel" preview that echoes
/// the exact returned structured JSON without writing synthetic rows to the database.
public struct McpQuickstartWelcomeCard: View {
    public static let mcpAddCommand = "claude mcp add holm -- npx -y holm-mcp"
    public static let skillAddCommand = "npx skills add tony-sha/holm"

    public let isEnglish: Bool
    public let lastDemoStatus: String?
    public let lastDemoResponseJson: String?
    public let onTryLivePanel: () -> Void
    public let onDismiss: () -> Void

    @State private var copiedCommand: String?
    @State private var copyResetTask: Task<Void, Never>?
    @Environment(\.colorScheme) private var colorScheme

    public init(
        isEnglish: Bool,
        lastDemoStatus: String? = nil,
        lastDemoResponseJson: String? = nil,
        onTryLivePanel: @escaping () -> Void,
        onDismiss: @escaping () -> Void
    ) {
        self.isEnglish = isEnglish
        self.lastDemoStatus = lastDemoStatus
        self.lastDemoResponseJson = lastDemoResponseJson
        self.onTryLivePanel = onTryLivePanel
        self.onDismiss = onDismiss
    }

    private var isDark: Bool { colorScheme == .dark }

    private var surfaceFill: Color {
        isDark
            ? Color(red: 0.11, green: 0.13, blue: 0.12)
            : DesignTokens.Brand.porcelainCanvas
    }

    private var borderColor: Color {
        isDark
            ? Color.white.opacity(0.11)
            : DesignTokens.Brand.hairlineBorder
    }

    private var secondaryInk: Color {
        isDark ? Color.white.opacity(0.72) : Color.secondary
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            headerRow

            Text(
                isEnglish
                    ? "Connect Claude Code, Codex, or Cursor to open calm native decision panels, visual QA canvases, and live local workspaces."
                    : "将 Claude Code、Codex 或 Cursor 接入本地外壳，即可弹出原生决策面板、视觉验收画布与实时工作台。"
            )
            .font(.callout)
            .foregroundStyle(secondaryInk)
            .fixedSize(horizontal: false, vertical: true)

            VStack(alignment: .leading, spacing: 8) {
                commandPill(
                    label: isEnglish ? "Add MCP server" : "添加 MCP 服务",
                    command: Self.mcpAddCommand
                )
                commandPill(
                    label: isEnglish ? "Install agent skill" : "安装助手技能",
                    command: Self.skillAddCommand
                )
            }

            HStack(spacing: 10) {
                Button(action: onTryLivePanel) {
                    Label(
                        isEnglish ? "Try a Live Panel" : "立即体验真实弹窗",
                        systemImage: "sparkles.rectangle.stack"
                    )
                    .font(.callout.weight(.semibold))
                    .foregroundStyle(isDark ? Color(red: 0.04, green: 0.10, blue: 0.09) : Color.white)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 7)
                    .background(
                        DesignTokens.Brand.pineAccent,
                        in: RoundedRectangle(cornerRadius: 8, style: .continuous)
                    )
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("quickstart.tryLivePanel")

                Text(isEnglish ? "In-process preview · nothing saved" : "内存演示 · 不写入本地记录")
                    .font(.caption)
                    .foregroundStyle(secondaryInk)

                Spacer(minLength: 0)
            }

            if let responseJson = lastDemoResponseJson, !responseJson.isEmpty {
                demoResultBlock(status: lastDemoStatus ?? "submitted", json: responseJson)
            }
        }
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(surfaceFill, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .strokeBorder(borderColor, lineWidth: 1)
        )
        .shadow(color: Color.black.opacity(isDark ? 0.25 : 0.04), radius: 10, x: 0, y: 4)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("quickstart.welcomeCard")
    }

    private var headerRow: some View {
        HStack(spacing: 8) {
            Circle()
                .fill(DesignTokens.toneColor(.positive))
                .frame(width: 8, height: 8)
                .accessibilityHidden(true)

            Text(isEnglish ? "Agent Shell Ready" : "Agent 原生外壳就绪")
                .font(.headline.weight(.semibold))
                .foregroundStyle(isDark ? Color.white : DesignTokens.Brand.pineAccent)

            Text(isEnglish ? "Local-only · Zero API Key" : "纯本地 · 免 API 密钥")
                .font(.caption2.weight(.semibold))
                .foregroundStyle(DesignTokens.Brand.pineAccent)
                .padding(.horizontal, 8)
                .padding(.vertical, 3)
                .background(
                    isDark
                        ? DesignTokens.Brand.pineAccent.opacity(0.24)
                        : DesignTokens.Brand.pineMist,
                    in: Capsule()
                )

            Spacer(minLength: 8)

            Button(action: onDismiss) {
                Image(systemName: "xmark")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(secondaryInk)
                    .frame(width: 24, height: 24)
                    .background(Color.primary.opacity(isDark ? 0.08 : 0.04), in: Circle())
            }
            .buttonStyle(.plain)
            .help(isEnglish ? "Dismiss welcome card" : "收起欢迎卡片")
            .accessibilityLabel(isEnglish ? "Dismiss welcome card" : "收起欢迎卡片")
            .accessibilityIdentifier("quickstart.dismiss")
        }
    }

    private func commandPill(label: String, command: String) -> some View {
        let isCopied = copiedCommand == command
        return HStack(spacing: 10) {
            Text(label)
                .font(.caption.weight(.medium))
                .foregroundStyle(secondaryInk)
                .frame(width: isEnglish ? 112 : 92, alignment: .leading)

            Text(command)
                .font(.system(.caption, design: .monospaced).weight(.medium))
                .foregroundStyle(isDark ? Color.white.opacity(0.92) : Color.primary)
                .lineLimit(1)
                .truncationMode(.middle)
                .textSelection(.enabled)

            Spacer(minLength: 4)

            Button {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(command, forType: .string)
                copiedCommand = command
                copyResetTask?.cancel()
                copyResetTask = Task { @MainActor in
                    try? await Task.sleep(for: .seconds(1.8))
                    if copiedCommand == command {
                        copiedCommand = nil
                    }
                }
            } label: {
                Label(
                    isCopied ? (isEnglish ? "Copied" : "已复制") : (isEnglish ? "Copy" : "复制"),
                    systemImage: isCopied ? "checkmark" : "doc.on.doc"
                )
                .font(.caption2.weight(.semibold))
            }
            .buttonStyle(.bordered)
            .controlSize(.mini)
            .tint(isCopied ? DesignTokens.toneColor(.positive) : DesignTokens.Brand.pineAccent)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(
            isDark ? Color.white.opacity(0.05) : Color.white.opacity(0.85),
            in: RoundedRectangle(cornerRadius: 10, style: .continuous)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .strokeBorder(borderColor, lineWidth: 0.75)
        )
    }

    private func demoResultBlock(status: String, json: String) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Image(systemName: "checkmark.circle.fill")
                    .font(.caption)
                    .foregroundStyle(DesignTokens.toneColor(.positive))
                Text(
                    isEnglish
                        ? "Live Panel Returned (\(status))"
                        : "演示弹窗已返回结果（\(status)）"
                )
                .font(.caption.weight(.semibold))
                Spacer()
                Button {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(json, forType: .string)
                } label: {
                    Label(isEnglish ? "Copy JSON" : "复制 JSON", systemImage: "doc.on.doc")
                        .font(.caption2.weight(.medium))
                }
                .buttonStyle(.borderless)
            }

            Text(prettyJson(json))
                .font(.system(.caption2, design: .monospaced))
                .foregroundStyle(isDark ? Color.white.opacity(0.86) : Color.primary)
                .lineLimit(12)
                .fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(10)
                .background(
                    isDark ? Color.black.opacity(0.28) : Color.black.opacity(0.035),
                    in: RoundedRectangle(cornerRadius: 8, style: .continuous)
                )
        }
        .padding(12)
        .background(
            DesignTokens.Brand.pineAccent.opacity(isDark ? 0.14 : 0.06),
            in: RoundedRectangle(cornerRadius: 10, style: .continuous)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .strokeBorder(DesignTokens.Brand.pineAccent.opacity(0.25), lineWidth: 0.75)
        )
    }

    private func prettyJson(_ raw: String) -> String {
        guard let data = raw.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data),
              let formatted = try? JSONSerialization.data(withJSONObject: obj, options: [.prettyPrinted, .sortedKeys]),
              let str = String(data: formatted, encoding: .utf8) else {
            return raw
        }
        return str
    }

    /// Builds the zero-DB in-process showcase panel record used by "Try a Live Panel".
    public static func makeLocalDemoRecord(isEnglish: Bool) -> McpPanelRequestRecord {
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let payload = McpPanelPayload(
            schemaVersion: 1,
            panelKind: "decision",
            title: isEnglish ? "Choose a Shell Accent Palette" : "选择外壳主色方案",
            summary: isEnglish
                ? "Try selecting a palette card, adding your own idea, or flagging a span. Closing returns the structured JSON right inside the welcome card."
                : "点击任意色卡方案、输入自定义想法，或标记节点与耗时区间。提交后会直接在欢迎卡片里展示结构化 JSON 返回值。",
            islandId: nil,
            sections: [
                McpPanelSection(
                    id: "palette_choice",
                    title: isEnglish ? "Visual Theme Options" : "配色方案对比",
                    kind: "choice_cards",
                    choiceCards: McpPanelChoiceCardsSpec(
                        selectionMode: "single",
                        options: [
                            McpPanelChoiceCardOption(
                                id: "nordic_pine",
                                title: isEnglish ? "Nordic Pine" : "北欧松绿",
                                badge: isEnglish ? "Balanced" : "均衡",
                                recommended: true,
                                risk: "low",
                                reversible: true,
                                summary: isEnglish
                                    ? "Warm porcelain canvas anchored by deep pine green."
                                    : "暖瓷底色配合深松绿主强调，适合长时间审阅。",
                                pros: isEnglish ? ["High AA contrast in light & dark mode"] : ["明暗双色均满足高对比度"],
                                cons: isEnglish ? ["Softer than neon developer themes"] : ["比霓虹主题更克制柔和"],
                                metrics: [
                                    McpPanelChoiceCardMetric(label: isEnglish ? "Contrast" : "对比度", value: "8.9:1", tone: "positive"),
                                    McpPanelChoiceCardMetric(label: "Delta E", value: "0.8", tone: "positive"),
                                ],
                                defaultSelected: true,
                                swatches: ["#F7F5F0", "#1F4E46", "#2D6A5E", "#D9E4DF"]
                            ),
                            McpPanelChoiceCardOption(
                                id: "slate_mono",
                                title: isEnglish ? "Slate Mono" : "石墨极简",
                                badge: isEnglish ? "Minimal" : "极简",
                                risk: "low",
                                reversible: true,
                                summary: isEnglish
                                    ? "Cool graphite neutral inspired by technical spec sheets."
                                    : "冷灰中性色阶，让代码差异和图表数据成为视觉焦点。",
                                pros: isEnglish ? ["Zero distraction around code diffs"] : ["代码对比阅读零干扰"],
                                cons: isEnglish ? ["Less warmth for demos"] : ["演示氛围相对偏冷"],
                                metrics: [
                                    McpPanelChoiceCardMetric(label: isEnglish ? "Contrast" : "对比度", value: "10.2:1", tone: "positive"),
                                    McpPanelChoiceCardMetric(label: isEnglish ? "Chroma" : "饱和度", value: "0.02", tone: "neutral"),
                                ],
                                swatches: ["#F4F6F8", "#334155", "#64748B"]
                            ),
                            McpPanelChoiceCardOption(
                                id: "amber_atelier",
                                title: isEnglish ? "Amber Atelier" : "琥珀工坊",
                                badge: isEnglish ? "Expressive" : "鲜明",
                                risk: "medium",
                                reversible: true,
                                summary: isEnglish
                                    ? "Warm terracotta accent for creative reviews."
                                    : "暖赤陶强调色，适合视觉创意与交互评审。",
                                pros: isEnglish ? ["Strong call-to-action emphasis"] : ["主按钮与决策焦点鲜明"],
                                cons: isEnglish ? ["Check contrast beside warning pills"] : ["需留意与警告标签的区分"],
                                metrics: [
                                    McpPanelChoiceCardMetric(label: isEnglish ? "Contrast" : "对比度", value: "6.1:1", tone: "warning"),
                                ],
                                swatches: ["#FBF8F3", "#9A4A2E", "#D97706"]
                            ),
                        ],
                        allowCustom: true,
                        customLabel: isEnglish ? "Other / My own idea" : "其他 / 我的想法",
                        customPlaceholder: isEnglish ? "Type your own palette or preference…" : "输入你自己的配色或修改建议…"
                    )
                ),
                McpPanelSection(
                    id: "rollout_topology",
                    title: isEnglish ? "Local Feedback Path" : "本地反馈链路",
                    kind: "node_graph",
                    nodeGraph: McpPanelNodeGraphSpec(
                        layout: "dag",
                        direction: "lr",
                        nodes: [
                            NodeGraphNode(id: "agent", label: "Coding Agent", subtitle: "MCP / holm demo", status: "healthy", badges: ["stdio"]),
                            NodeGraphNode(id: "queue", label: isEnglish ? "Local Queue" : "本地队列", subtitle: isEnglish ? "in-process demo" : "内存演示", status: "active", badges: ["zero-net"]),
                            NodeGraphNode(id: "shell", label: "Holm.app", subtitle: isEnglish ? "Native panel" : "原生弹窗", status: "healthy", badges: ["SwiftUI"]),
                        ],
                        edges: [
                            NodeGraphEdge(from: "agent", to: "queue", label: isEnglish ? "send" : "发送", style: "solid"),
                            NodeGraphEdge(from: "queue", to: "shell", label: isEnglish ? "render" : "渲染", style: "dashed"),
                        ],
                        selectable: true
                    )
                ),
                McpPanelSection(
                    id: "render_trace",
                    title: isEnglish ? "Panel Readiness Trace" : "弹窗响应耗时",
                    kind: "interval_track",
                    intervalTrack: McpPanelIntervalTrackSpec(
                        mode: "waterfall",
                        totalMs: 420,
                        unitLabel: "ms",
                        intervals: [
                            IntervalTrackEntry(id: "total", label: isEnglish ? "Total Roundtrip" : "总耗时", startMs: 0, durationMs: 420, status: "ok", metricBadge: "420ms"),
                            IntervalTrackEntry(id: "parse", parentId: "total", label: isEnglish ? "Decode Payload" : "解析请求", startMs: 0, durationMs: 85, status: "ok", metricBadge: "85ms"),
                            IntervalTrackEntry(id: "paint", parentId: "total", label: isEnglish ? "Panel Render" : "渲染面板", startMs: 100, durationMs: 280, status: "running", metricBadge: "280ms"),
                        ]
                    )
                ),
            ],
            actions: [
                McpPanelAction(id: "confirm", label: isEnglish ? "Confirm Selection" : "确认所选方案", style: .primary),
                McpPanelAction(id: "revise", label: isEnglish ? "Revise Options" : "调整方案", style: .secondary),
            ],
            allowComment: true,
            preset: "compare_options"
        )
        let encoded = (try? JSONEncoder().encode(payload)).flatMap { String(data: $0, encoding: .utf8) } ?? "{}"
        return McpPanelRequestRecord(
            requestId: "local_demo_\(nowMs)",
            clientName: "holm-demo",
            panelKind: "decision",
            title: payload.title,
            summary: payload.summary,
            islandId: nil,
            payloadJson: encoded,
            status: "pending",
            createdAtMs: nowMs,
            expiresAtMs: nowMs + 180_000
        )
    }
}
#endif
