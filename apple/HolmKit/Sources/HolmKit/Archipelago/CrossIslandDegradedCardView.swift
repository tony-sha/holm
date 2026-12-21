import SwiftUI

/// Soft dashed-border placeholder rendered when a cross-island read-only query degrades
/// (deleted target island, renamed entity/field, or schema mismatch). Never blocks sibling views.
public struct CrossIslandDegradedCardView: View {
    public let node: FlatResolvedNode
    public let props: ErrorPlaceholderProps
    public let context: RenderContext

    public init(node: FlatResolvedNode, props: ErrorPlaceholderProps, context: RenderContext) {
        self.node = node
        self.props = props
        self.context = context
    }

    public var body: some View {
        let isEnglish = HolmKitL10n.isEnglish()
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack(alignment: .top, spacing: DesignTokens.Spacing.sm) {
                Image(systemName: "link.badge.plus")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .padding(.top, 2)

                VStack(alignment: .leading, spacing: 2) {
                    Text(CrossIslandDegradationCode.localizedTitle(for: props.code, isEnglish: isEnglish))
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(.primary)

                    Text(props.message)
                        .font(.caption)
                        .foregroundStyle(.secondary)

                    Text(CrossIslandDegradationCode.localizedSubtitle(isEnglish: isEnglish))
                        .font(.caption2)
                        .foregroundStyle(.tertiary)
                }

                Spacer(minLength: 0)
            }

            if !context.isPreviewMode, let handler = context.onRequestAiModify {
                Button {
                    guard !context.blocksBusinessInteraction else { return }
                    handler(node.irNodeId, props.suggestedFixPrompt)
                } label: {
                    Label(
                        isEnglish ? "Rebind in Shaper" : "在 Shaper 中重新绑定",
                        systemImage: "sparkles"
                    )
                    .font(.caption.weight(.medium))
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .allowsHitTesting(!context.isSelectionMode)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(DesignTokens.Spacing.md)
        .background(
            DesignTokens.cardBackground.opacity(0.65),
            in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
        )
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(
                    Color.secondary.opacity(0.35),
                    style: StrokeStyle(lineWidth: 1, dash: [5, 4])
                )
        )
    }
}
