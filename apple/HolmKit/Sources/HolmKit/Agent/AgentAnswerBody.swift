import SwiftUI

/// Bounded, readable body for a long agent answer.
///
/// The answer is rendered as line-preserving Markdown (bold + bullets) inside a
/// vertically scrollable region whose height is capped. This is the Item 77
/// replacement for the bare wrapping `Text`, which the parent VStack could
/// compress below the content's ideal height, causing SwiftUI to tail-truncate
/// the reply with an ellipsis and make the final paragraphs unreachable.
///
/// Safety note: the cap is an explicit finite frame, so this view never reports a
/// content-min height proportional to the full reply. The old root-level
/// `.fixedSize(vertical: true)` that grew the window (white-screen regression) is
/// intentionally not used.
struct AgentAnswerBody: View {
    let answer: String
    var isEnglish: Bool = false
    var accent: Color = .accentColor
    /// Controller-owned expansion state (drives the taller cap + label).
    var expanded: Bool = false
    var onToggleExpand: (() -> Void)? = nil

    /// Compact cap shown by default; roughly 14–15 callout lines.
    static let compactHeight: CGFloat = 300
    /// Taller cap used after "Expand"; still bounded so the window/canvas keep
    /// their geometry and the answer remains internally scrollable if needed.
    static let expandedHeight: CGFloat = 560

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var contentHeight: CGFloat = 0

    private var attributed: AttributedString {
        AgentAnswerMarkdown.attributed(answer)
    }

    private var cap: CGFloat { expanded ? Self.expandedHeight : Self.compactHeight }

    /// Hug short answers; cap long ones. Before the first geometry pass fall
    /// back to the cap so long replies are laid out at their final size.
    private var bodyHeight: CGFloat {
        guard contentHeight > 0 else { return cap }
        return min(contentHeight, cap)
    }

    /// The expand control is only offered once the reply genuinely overflows the
    /// compact cap, so short answers never get a redundant button.
    private var isLongAnswer: Bool { contentHeight > Self.compactHeight + 1 }

    private var expandText: String {
        isEnglish ? "Show full answer" : "展开全文"
    }

    private var collapseText: String {
        isEnglish ? "Show less" : "收起全文"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
            ScrollView(.vertical) {
                Text(attributed)
                    .font(.callout)
                    .foregroundStyle(.primary)
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
                    .onGeometryChange(for: CGFloat.self) { proxy in
                        proxy.size.height
                    } action: { _, height in
                        contentHeight = height
                    }
            }
            .scrollIndicators(.automatic)
            .frame(maxWidth: .infinity)
            .frame(height: bodyHeight)
            .clipped()
            .accessibilityIdentifier("agentAnswerScroll")
            .accessibilityLabel(isEnglish ? "Answer text" : "回答内容")

            if isLongAnswer {
                Button {
                    HolmReducedMotion.perform(.easeOut(duration: 0.18), reduceMotion: reduceMotion) {
                        onToggleExpand?()
                    }
                } label: {
                    HStack(spacing: 3) {
                        Text(expanded ? collapseText : expandText)
                        Image(systemName: expanded ? "chevron.up" : "chevron.down")
                            .font(.caption2.weight(.bold))
                    }
                    .font(.caption2.weight(.semibold))
                }
                .buttonStyle(.plain)
                .foregroundStyle(accent)
                .accessibilityIdentifier("agentAnswerExpandToggle")
                .accessibilityLabel(expanded ? collapseText : expandText)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}
