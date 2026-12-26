import SwiftUI

/// Candidate discovered local engine & model for the zero-API-key icebreaker bar.
public struct LocalIcebreakerCandidate: Sendable, Equatable {
    public let service: LocalServiceDiscovery
    public let modelId: String
    public let modelDisplayName: String

    public init(
        service: LocalServiceDiscovery,
        modelId: String,
        modelDisplayName: String
    ) {
        self.service = service
        self.modelId = modelId
        self.modelDisplayName = modelDisplayName
    }

    public var engineShortName: String {
        switch service.providerId {
        case "ollama": return "Ollama"
        case "lm_studio": return "LM Studio"
        case "mlx": return "MLX"
        case "local_gateway": return HolmKitL10n.isEnglish() ? "Local Gateway" : "本机网关"
        default: return service.displayName
        }
    }

    public var displaySummary: String {
        "\(engineShortName) · \(modelDisplayName)"
    }
}

/// Zero-API-key one-click enablement bar displayed at the top of Shaper when no cloud API key
/// is configured and a local inference engine (Ollama / LM Studio / MLX / Local Gateway) is detected.
public struct LocalIcebreakerBanner: View {
    public let candidate: LocalIcebreakerCandidate
    public let isEnglish: Bool
    public let onEnable: () -> Void

    public init(
        candidate: LocalIcebreakerCandidate,
        isEnglish: Bool = HolmKitL10n.isEnglish(),
        onEnable: @escaping () -> Void
    ) {
        self.candidate = candidate
        self.isEnglish = isEnglish
        self.onEnable = onEnable
    }

    private var titleText: String {
        if isEnglish {
            return "Detected local model: \(candidate.displaySummary)"
        }
        return "检测到本机模型 \(candidate.displaySummary)"
    }

    private var subtitleText: String {
        if isEnglish {
            return "100% local & offline · 0 API Key"
        }
        return "纯本地离线 · 0 API Key · 即点即用"
    }

    private var buttonLabel: String {
        isEnglish ? "Enable Now" : "一键启用"
    }

    public var body: some View {
        HStack(alignment: .center, spacing: DesignTokens.Spacing.sm) {
            Image(systemName: "bolt.shield.fill")
                .font(.subheadline)
                .foregroundStyle(DesignTokens.toneColor(.positive))

            VStack(alignment: .leading, spacing: 2) {
                Text(titleText)
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.primary)
                    .lineLimit(2)
                    .fixedSize(horizontal: false, vertical: true)

                Text(subtitleText)
                    .font(.caption2)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }

            Spacer(minLength: 4)

            Button(buttonLabel) {
                onEnable()
            }
            .buttonStyle(.borderedProminent)
            .tint(DesignTokens.toneColor(.positive))
            .controlSize(.small)
            .help(
                isEnglish
                    ? "Configure \(candidate.engineShortName) with \(candidate.modelDisplayName) locally (no API key required)"
                    : "一键启用本机 \(candidate.engineShortName)（\(candidate.modelDisplayName)），全程离线无需 API Key"
            )
        }
        .padding(DesignTokens.Spacing.sm)
        .background(
            DesignTokens.toneColor(.positive).opacity(0.10),
            in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
        )
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                .strokeBorder(DesignTokens.toneColor(.positive).opacity(0.28), lineWidth: 1)
        )
        .accessibilityElement(children: .contain)
    }
}
