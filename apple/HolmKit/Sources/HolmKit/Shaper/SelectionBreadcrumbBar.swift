import SwiftUI

/// Floating bar shown at the bottom of a `PointToEditHost` while selection mode is active.
///
/// - No selection: hint text + "取消".
/// - Selection: horizontally scrollable ancestor breadcrumb (tap any level to re-target the selection),
///   a primary **AI 修改** button (macOS `⌘⇧↵`, distinct from the Shaper panel's `⌘↵`) and **退出** (`Esc`).
public struct SelectionBreadcrumbBar: View {
    public let selection: PointToEditSelection?
    public let accentColor: Color
    public let isShortcutSuppressed: Bool
    public let onSelectLevel: (String) -> Void
    public let onAiModify: () -> Void
    public let onExit: () -> Void

    public init(
        selection: PointToEditSelection?,
        accentColor: Color = .accentColor,
        isShortcutSuppressed: Bool = false,
        onSelectLevel: @escaping (String) -> Void,
        onAiModify: @escaping () -> Void,
        onExit: @escaping () -> Void
    ) {
        self.selection = selection
        self.accentColor = accentColor
        self.isShortcutSuppressed = isShortcutSuppressed
        self.onSelectLevel = onSelectLevel
        self.onAiModify = onAiModify
        self.onExit = onExit
    }

    public var body: some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            if let selection {
                breadcrumb(for: selection)
                aiModifyButton
                exitButton(label: "退出")
            } else {
                Image(systemName: "scope")
                    .foregroundStyle(accentColor)
                Text("点击任意组件进行框选 · 可正常上下滚动页面")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
                Spacer(minLength: 4)
                exitButton(label: "取消")
            }
        }
        .padding(.horizontal, DesignTokens.Spacing.md)
        .padding(.vertical, DesignTokens.Spacing.sm)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 14))
        .overlay(
            RoundedRectangle(cornerRadius: 14)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
        .shadow(color: .black.opacity(0.12), radius: 10, y: 4)
        .padding(.horizontal, DesignTokens.Spacing.lg)
        .padding(.bottom, DesignTokens.Spacing.lg)
    }

    private func breadcrumb(for selection: PointToEditSelection) -> some View {
        ScrollViewReader { proxy in
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 4) {
                    ForEach(Array(selection.breadcrumbPath.enumerated()), id: \.element.renderId) { index, item in
                        if index > 0 {
                            Image(systemName: "chevron.right")
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(.tertiary)
                        }
                        crumb(item, isActive: item.renderId == selection.renderId)
                            .id(item.renderId)
                    }
                }
                .padding(.vertical, 2)
            }
            .onAppear {
                proxy.scrollTo(selection.renderId, anchor: .center)
            }
            .onChange(of: selection.renderId) { _, renderId in
                withAnimation(.snappy(duration: 0.2)) {
                    proxy.scrollTo(renderId, anchor: .center)
                }
            }
        }
    }

    private func crumb(_ item: AncestorBreadcrumbItem, isActive: Bool) -> some View {
        Button {
            onSelectLevel(item.renderId)
        } label: {
            Text(item.displayLabel)
                .font(.caption.weight(isActive ? .semibold : .regular))
                .lineLimit(1)
                .padding(.horizontal, 10)
                .padding(.vertical, 5)
                .background(
                    isActive ? accentColor : accentColor.opacity(0.10),
                    in: Capsule()
                )
                .foregroundStyle(isActive ? Color.white : accentColor)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("选择层级 \(item.displayLabel)")
    }

    @ViewBuilder
    private var aiModifyButton: some View {
        let button = Button(action: onAiModify) {
            Label("AI 修改", systemImage: "sparkles")
                .font(.caption.weight(.semibold))
        }
        .buttonStyle(.borderedProminent)
        .controlSize(.small)
        .tint(accentColor)
        #if os(macOS)
        if isShortcutSuppressed {
            button
                .help("带着当前选中的组件唤起 Shaper (⌘⇧↵)")
        } else {
            button
                .keyboardShortcut(.return, modifiers: [.command, .shift])
                .help("带着当前选中的组件唤起 Shaper (⌘⇧↵)")
        }
        #else
        button
        #endif
    }

    @ViewBuilder
    private func exitButton(label: String) -> some View {
        let button = Button(label, action: onExit)
            .buttonStyle(.bordered)
            .controlSize(.small)
        #if os(macOS)
        if isShortcutSuppressed {
            button
                .help("退出点选模式 (Esc)")
        } else {
            button
                .keyboardShortcut(.cancelAction)
                .help("退出点选模式 (Esc)")
        }
        #else
        button
        #endif
    }
}
