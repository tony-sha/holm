#if os(macOS)
import AppKit
import HolmKit
import SwiftUI

/// Persistent macOS desk showing resolved native decision panel history (`mcp_panel_requests`).
public struct RecentDecisionsView: View {
    public let items: [McpPanelHistoryItem]
    public let isEnglish: Bool
    public let onOpenWorkspace: (String) -> Void
    public let onTryLivePanel: () -> Void
    public let onRefresh: () async -> Void

    @State private var expandedIds: Set<String> = []
    @State private var copiedId: String?
    @Environment(\.colorScheme) private var colorScheme

    public init(
        items: [McpPanelHistoryItem],
        isEnglish: Bool,
        onOpenWorkspace: @escaping (String) -> Void,
        onTryLivePanel: @escaping () -> Void,
        onRefresh: @escaping () async -> Void
    ) {
        self.items = items
        self.isEnglish = isEnglish
        self.onOpenWorkspace = onOpenWorkspace
        self.onTryLivePanel = onTryLivePanel
        self.onRefresh = onRefresh
    }

    private var isDark: Bool { colorScheme == .dark }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                headerRow

                if items.isEmpty {
                    emptyStateCard
                } else {
                    LazyVStack(alignment: .leading, spacing: 12) {
                        ForEach(items) { item in
                            decisionCard(item)
                        }
                    }
                }
            }
            .padding(24)
            .frame(maxWidth: 960, alignment: .leading)
            .frame(maxWidth: .infinity, alignment: .center)
        }
        .background(isDark ? Color.clear : DesignTokens.Brand.porcelainCanvas.opacity(0.45))
        .navigationTitle(isEnglish ? "Recent Decisions" : "最近决策")
        .task {
            await onRefresh()
        }
    }

    private var headerRow: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            VStack(alignment: .leading, spacing: 3) {
                Text(isEnglish ? "Recent Decisions" : "最近决策")
                    .font(.title2.weight(.semibold))
                Text(
                    isEnglish
                        ? "Resolved native decision panels kept locally on this Mac."
                        : "本机已完成处理的原生决策面板记录。"
                )
                .font(.callout)
                .foregroundStyle(.secondary)
            }
            Spacer()
            Button {
                Task { await onRefresh() }
            } label: {
                Label(isEnglish ? "Refresh" : "刷新", systemImage: "arrow.clockwise")
                    .font(.caption.weight(.medium))
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
        }
    }

    private var emptyStateCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            Label(
                isEnglish ? "No resolved decisions yet" : "还没有已处理的决策记录",
                systemImage: "tray"
            )
            .font(.headline)

            Text(
                isEnglish
                    ? "Run holm demo in your terminal or trigger a live preview panel to see structured decisions land here."
                    : "在终端运行 holm demo 或点击下方按钮体验一次真实弹窗，处理后的结构化结果会保存在这里。"
            )
            .font(.callout)
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)

            HStack(spacing: 10) {
                Button(action: onTryLivePanel) {
                    Label(
                        isEnglish ? "Try a Live Panel" : "立即体验真实弹窗",
                        systemImage: "sparkles.rectangle.stack"
                    )
                }
                .buttonStyle(.borderedProminent)
                .tint(DesignTokens.Brand.pineAccent)

                Text("holm demo")
                    .font(.system(.caption, design: .monospaced).weight(.medium))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .background(Color.primary.opacity(0.06), in: RoundedRectangle(cornerRadius: 8))
            }
        }
        .padding(22)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }

    private func decisionCard(_ item: McpPanelHistoryItem) -> some View {
        let statusInfo = statusPresentation(item.status)
        let parsed = ParsedDecisionResponse.parse(item.responseJson)
        let isExpanded = expandedIds.contains(item.id)
        let isCopied = copiedId == item.id

        return VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Text(statusInfo.label)
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(statusInfo.color)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(statusInfo.color.opacity(0.12), in: Capsule())

                Text(item.title)
                    .font(.headline.weight(.semibold))
                    .lineLimit(2)

                Spacer(minLength: 8)

                Text(relativeTimestamp(ms: item.resolvedAtMs ?? item.createdAtMs))
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(.secondary)
            }

            if !item.summary.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                Text(item.summary)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }

            if !parsed.isEmpty {
                HStack(spacing: 8) {
                    if let action = parsed.actionLabel ?? parsed.actionId {
                        summaryPill(
                            icon: "checkmark.circle",
                            text: isEnglish ? "Decision: \(action)" : "结果：\(action)"
                        )
                    }
                    if !parsed.selectedIds.isEmpty {
                        summaryPill(
                            icon: "square.grid.2x2",
                            text: parsed.selectedIds.joined(separator: ", ")
                        )
                    }
                    if parsed.annotationCount > 0 {
                        summaryPill(
                            icon: "mappin.and.ellipse",
                            text: isEnglish
                                ? (parsed.annotationCount == 1 ? "1 note" : "\(parsed.annotationCount) notes")
                                : "\(parsed.annotationCount) 条批注"
                        )
                    }
                }

                if let comment = parsed.comment, !comment.isEmpty {
                    Text("\"\(comment)\"")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .italic()
                        .lineLimit(2)
                }
            }

            HStack(spacing: 8) {
                if let islandId = item.islandId, !islandId.isEmpty {
                    Button {
                        onOpenWorkspace(islandId)
                    } label: {
                        Label(
                            isEnglish ? "Open Workspace" : "打开工作台",
                            systemImage: "arrow.up.right.square"
                        )
                        .font(.caption.weight(.medium))
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                }

                if let rawJson = item.responseJson, !rawJson.isEmpty {
                    Button {
                        if isExpanded {
                            expandedIds.remove(item.id)
                        } else {
                            expandedIds.insert(item.id)
                        }
                    } label: {
                        Label(
                            isExpanded
                                ? (isEnglish ? "Hide JSON" : "收起 JSON")
                                : (isEnglish ? "Show JSON" : "查看 JSON"),
                            systemImage: isExpanded ? "chevron.up" : "chevron.down"
                        )
                        .font(.caption.weight(.medium))
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)

                    Button {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(prettyJson(rawJson), forType: .string)
                        copiedId = item.id
                    } label: {
                        Label(
                            isCopied ? (isEnglish ? "Copied" : "已复制") : (isEnglish ? "Copy JSON" : "复制 JSON"),
                            systemImage: isCopied ? "checkmark" : "doc.on.doc"
                        )
                        .font(.caption.weight(.medium))
                    }
                    .buttonStyle(.borderless)
                    .controlSize(.small)
                }

                Spacer()
            }

            if isExpanded, let rawJson = item.responseJson, !rawJson.isEmpty {
                Text(prettyJson(rawJson))
                    .font(.system(.caption2, design: .monospaced))
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(10)
                    .background(
                        isDark ? Color.black.opacity(0.28) : Color.black.opacity(0.035),
                        in: RoundedRectangle(cornerRadius: 8, style: .continuous)
                    )
            }
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }

    private func summaryPill(icon: String, text: String) -> some View {
        HStack(spacing: 4) {
            Image(systemName: icon)
                .font(.caption2)
            Text(text)
                .font(.caption2.weight(.medium))
                .lineLimit(1)
        }
        .foregroundStyle(DesignTokens.Brand.pineAccent)
        .padding(.horizontal, 8)
        .padding(.vertical, 3)
        .background(DesignTokens.Brand.pineMist.opacity(isDark ? 0.2 : 1.0), in: Capsule())
    }

    private func statusPresentation(_ status: String) -> (label: String, color: Color) {
        switch status {
        case "submitted":
            return (isEnglish ? "Submitted" : "已提交", DesignTokens.toneColor(.positive))
        case "cancelled":
            return (isEnglish ? "Cancelled" : "已取消", .secondary)
        case "timed_out":
            return (isEnglish ? "Timed Out" : "已超时", DesignTokens.toneColor(.warning))
        case "superseded":
            return (isEnglish ? "Superseded" : "已替代", .secondary)
        default:
            return (status, .secondary)
        }
    }

    private func relativeTimestamp(ms: Int64) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(ms) / 1000.0)
        let formatter = RelativeDateTimeFormatter()
        formatter.unitsStyle = .short
        formatter.locale = isEnglish ? Locale(identifier: "en_US") : Locale(identifier: "zh_Hans")
        return formatter.localizedString(for: date, relativeTo: Date())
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

    struct ParsedDecisionResponse {
        let actionId: String?
        let actionLabel: String?
        let selectedIds: [String]
        let comment: String?
        let annotationCount: Int

        var isEmpty: Bool {
            actionId == nil && actionLabel == nil && selectedIds.isEmpty && (comment?.isEmpty ?? true) && annotationCount == 0
        }

        static func parse(_ rawJson: String?) -> ParsedDecisionResponse {
            guard let rawJson,
                  let data = rawJson.data(using: .utf8),
                  let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
                return ParsedDecisionResponse(actionId: nil, actionLabel: nil, selectedIds: [], comment: nil, annotationCount: 0)
            }
            let actionId = obj["action_id"] as? String
            let actionLabel = obj["action_label"] as? String
            let comment = (obj["comment"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
            var selected: [String] = []
            if let selDict = obj["selections"] as? [String: [String]] {
                for key in selDict.keys.sorted() {
                    if let list = selDict[key] {
                        selected.append(contentsOf: list)
                    }
                }
            }
            let annotationCount = (obj["annotations"] as? [[String: Any]])?.count ?? 0
            return ParsedDecisionResponse(
                actionId: actionId,
                actionLabel: actionLabel,
                selectedIds: selected,
                comment: (comment?.isEmpty == false) ? comment : nil,
                annotationCount: annotationCount
            )
        }
    }
}
#endif
