import CoreImage
import CoreImage.CIFilterBuiltins
import Foundation
import ImageIO
import SwiftUI
import UniformTypeIdentifiers

/// Vertical `1080×1440` shareable blueprint poster displaying the island's visual summary,
/// theme badge, privacy declaration, and either a scannable Tier 1/2 QR code or an honest
/// Tier 3 file/clipboard clone guide.
public struct BlueprintPosterView: View {
    public let data: BlueprintCardData
    public let isEnglish: Bool

    public static let posterWidth: CGFloat = 1080
    public static let posterHeight: CGFloat = 1440

    public init(data: BlueprintCardData, isEnglish: Bool = false) {
        self.data = data
        self.isEnglish = isEnglish
    }

    private var palette: BlueprintPosterPalette {
        data.themeStyle.posterPalette
    }

    private var titleFont: Font {
        if palette.usesMonospace {
            return .system(size: 64, weight: .bold, design: .monospaced)
        }
        if palette.usesSerif {
            return .system(size: 68, weight: .semibold, design: .serif)
        }
        return .system(size: 66, weight: .bold, design: .default)
    }

    private var labelFont: Font {
        palette.usesMonospace
            ? .system(size: 24, weight: .semibold, design: .monospaced)
            : .system(size: 24, weight: .semibold, design: .default)
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 44) {
            headerSection
            previewCardSection
            Spacer(minLength: 0)
            footerSection
        }
        .padding(72)
        .frame(width: Self.posterWidth, height: Self.posterHeight, alignment: .topLeading)
        .background(palette.canvas)
    }

    private var headerSection: some View {
        VStack(alignment: .leading, spacing: 24) {
            HStack(spacing: 16) {
                Text("HOLM BLUEPRINT")
                    .font(.system(size: 22, weight: .bold, design: .monospaced))
                    .foregroundStyle(palette.accent)
                    .tracking(2.4)

                Spacer()

                Text(data.themeStyle.displayName(isEnglish: isEnglish))
                    .font(.system(size: 22, weight: .semibold))
                    .padding(.horizontal, 20)
                    .padding(.vertical, 10)
                    .background(palette.accent, in: RoundedRectangle(cornerRadius: palette.hardBorder ? 4 : 999))
                    .foregroundStyle(data.themeStyle == .cyberTelemetry ? Color(red: 0.02, green: 0.13, blue: 0.11) : Color.white)
            }

            Text(data.islandName)
                .font(titleFont)
                .foregroundStyle(palette.ink)
                .lineLimit(2)

            if !data.subtitle.isEmpty {
                Text(data.subtitle)
                    .font(.system(size: 30, weight: .regular))
                    .foregroundStyle(palette.muted)
                    .lineLimit(2)
            }
        }
    }

    private var previewCardSection: some View {
        VStack(alignment: .leading, spacing: 36) {
            HStack(spacing: 24) {
                statPill(
                    label: isEnglish ? "ENTITIES" : "数据实体",
                    value: "\(data.entityCount)"
                )
                statPill(
                    label: isEnglish ? "VIEWS" : "视图页面",
                    value: "\(data.viewCount)"
                )
                statPill(
                    label: isEnglish ? "REMINDERS" : "本地提醒",
                    value: "\(data.reminderCount)"
                )
            }

            VStack(alignment: .leading, spacing: 18) {
                Text(isEnglish ? "VISUAL STRUCTURE" : "主题结构预览")
                    .font(.system(size: 20, weight: .semibold, design: .monospaced))
                    .foregroundStyle(palette.muted)
                    .tracking(1.6)

                HStack(alignment: .bottom, spacing: 20) {
                    ForEach(Array([0.38, 0.72, 0.54, 0.92, 0.65, 0.81, 0.48].enumerated()), id: \.offset) { idx, ratio in
                        RoundedRectangle(cornerRadius: palette.hardBorder ? 0 : 10)
                            .fill(idx == 3 ? palette.accent : palette.accent.opacity(0.32))
                            .frame(maxWidth: .infinity)
                            .frame(height: 280 * ratio)
                    }
                }
                .frame(height: 290, alignment: .bottom)
            }
            .padding(44)
            .background(palette.card, in: RoundedRectangle(cornerRadius: palette.cornerRadius))
            .overlay(
                RoundedRectangle(cornerRadius: palette.cornerRadius)
                    .strokeBorder(palette.border, lineWidth: palette.hardBorder ? 4 : 2)
            )
            .shadow(
                color: palette.hardBorder ? palette.ink : .clear,
                radius: 0,
                x: palette.hardBorder ? 8 : 0,
                y: palette.hardBorder ? 8 : 0
            )
        }
    }

    private func statPill(label: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(label)
                .font(.system(size: 18, weight: .semibold, design: .monospaced))
                .foregroundStyle(palette.muted)
            Text(value)
                .font(.system(size: 46, weight: .bold, design: palette.usesMonospace ? .monospaced : .default))
                .foregroundStyle(palette.ink)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(28)
        .background(palette.card, in: RoundedRectangle(cornerRadius: palette.cornerRadius))
        .overlay(
            RoundedRectangle(cornerRadius: palette.cornerRadius)
                .strokeBorder(palette.border, lineWidth: palette.hardBorder ? 4 : 2)
        )
    }

    private var footerSection: some View {
        HStack(alignment: .bottom, spacing: 40) {
            VStack(alignment: .leading, spacing: 18) {
                Text(data.tier.badgeText(isEnglish: isEnglish))
                    .font(labelFont)
                    .foregroundStyle(palette.accent)

                VStack(alignment: .leading, spacing: 8) {
                    Text(isEnglish ? "0 personal records · 0 sync keys" : "0 个人记录 · 0 同步密钥")
                        .font(.system(size: 26, weight: .semibold))
                        .foregroundStyle(palette.ink)
                    Text(isEnglish ? "Cross-island writes default OFF on import." : "导入后所有跨岛写权限默认关闭。")
                        .font(.system(size: 22))
                        .foregroundStyle(palette.muted)
                }

                Text("holm:// · MIT · Local-first")
                    .font(.system(size: 20, design: .monospaced))
                    .foregroundStyle(palette.muted)
            }

            Spacer(minLength: 0)

            qrOrFallbackCard
        }
        .padding(40)
        .background(palette.card, in: RoundedRectangle(cornerRadius: palette.cornerRadius))
        .overlay(
            RoundedRectangle(cornerRadius: palette.cornerRadius)
                .strokeBorder(palette.border, lineWidth: palette.hardBorder ? 4 : 2)
        )
    }

    @ViewBuilder
    private var qrOrFallbackCard: some View {
        if let payload = data.qrPayload,
           data.tier != .tier3Fallback,
           let cgImage = BlueprintPosterRenderer.makeQRCodeCGImage(from: payload) {
            VStack(spacing: 12) {
                Image(decorative: cgImage, scale: 1.0)
                    .interpolation(.none)
                    .resizable()
                    .scaledToFit()
                    .frame(width: 240, height: 240)
                    .padding(18)
                    .background(Color.white, in: RoundedRectangle(cornerRadius: 12))
                Text(isEnglish ? "Scan to clone in 1s" : "扫码 1 秒克隆")
                    .font(.system(size: 20, weight: .semibold))
                    .foregroundStyle(palette.ink)
            }
        } else {
            VStack(alignment: .leading, spacing: 14) {
                Image(systemName: "doc.on.doc.fill")
                    .font(.system(size: 42))
                    .foregroundStyle(palette.accent)
                Text(isEnglish ? "File / Clipboard Clone" : "文件 / 剪贴板克隆")
                    .font(.system(size: 24, weight: .bold))
                    .foregroundStyle(palette.ink)
                Text(
                    isEnglish
                        ? "Blueprint is \(data.uriByteLen) B (> \(BlueprintURLParser.maxQrUriBytes) B). No dense QR generated."
                        : "蓝图体积 \(data.uriByteLen) B（超 \(BlueprintURLParser.maxQrUriBytes) B），诚实省略死码。"
                )
                .font(.system(size: 18))
                .foregroundStyle(palette.muted)
                .fixedSize(horizontal: false, vertical: true)
            }
            .padding(24)
            .frame(width: 290, height: 280, alignment: .leading)
            .background(palette.canvas, in: RoundedRectangle(cornerRadius: 16))
            .overlay(
                RoundedRectangle(cornerRadius: 16)
                    .strokeBorder(palette.border, style: StrokeStyle(lineWidth: 2, dash: [8, 6]))
            )
        }
    }
}

/// Renders `BlueprintPosterView` to a `1080×1440` PNG `Data` blob and generates crisp QR images.
public enum BlueprintPosterRenderer {
    /// Generates a pixel-aligned CoreImage QR code with ECC level `M` and quiet zone padding.
    public nonisolated static func makeQRCodeCGImage(from string: String) -> CGImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(string.utf8)
        filter.correctionLevel = "M"
        guard let outputImage = filter.outputImage else { return nil }
        let quietZone = outputImage.cropped(to: outputImage.extent.insetBy(dx: -4, dy: -4))
        let scaled = quietZone.transformed(by: CGAffineTransform(scaleX: 8, y: 8))
        let context = CIContext()
        return context.createCGImage(scaled, from: scaled.extent)
    }

    /// Renders a `1080×1440` PNG byte buffer on `@MainActor` using SwiftUI `ImageRenderer`.
    @MainActor
    public static func renderPNG(data: BlueprintCardData, isEnglish: Bool = false) -> Data? {
        let view = BlueprintPosterView(data: data, isEnglish: isEnglish)
        let renderer = ImageRenderer(content: view)
        renderer.scale = 1.0
        renderer.proposedSize = ProposedViewSize(
            width: BlueprintPosterView.posterWidth,
            height: BlueprintPosterView.posterHeight
        )
        guard let cgImage = renderer.cgImage else { return nil }
        let mutableData = NSMutableData()
        guard let destination = CGImageDestinationCreateWithData(
            mutableData,
            UTType.png.identifier as CFString,
            1,
            nil
        ) else {
            return nil
        }
        CGImageDestinationAddImage(destination, cgImage, nil)
        guard CGImageDestinationFinalize(destination) else { return nil }
        return mutableData as Data
    }
}
