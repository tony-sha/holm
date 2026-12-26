import SwiftUI

/// Visual Theme Studio sheet allowing zero-token live switching across Holm's 12 curated styles,
/// 4 safe tuning knobs (`accent`, `surface`, `typography`, `density`), and optional ambient banner.
///
/// Integrators mount this sheet from `⋯ → Appearance / 外观主题`, sidebar context menu, or `⌘K`.
public struct ThemeStudioView: View {
    @State private var store: ThemeStudioStore
    private let islandName: String
    private let onSave: @MainActor (HolmThemeSpec) async throws -> Void
    private let onCancel: @MainActor () -> Void
    private let onOpenThemePacks: (() -> Void)?
    private let onSaveCover: (@MainActor (GeneratedIslandCover) async throws -> Void)?
    private let onRefineWithAI: (() -> Void)?

    @State private var generatedCover: GeneratedIslandCover?
    @State private var coverStatusMessage: String?

    @Environment(\.colorScheme) private var systemColorScheme
    @Environment(\.dismiss) private var dismiss

    public init(
        islandName: String,
        initialTheme: HolmThemeSpec = .default,
        onOpenThemePacks: (() -> Void)? = nil,
        onSaveCover: (@MainActor (GeneratedIslandCover) async throws -> Void)? = nil,
        onRefineWithAI: (() -> Void)? = nil,
        onSave: @escaping @MainActor (HolmThemeSpec) async throws -> Void,
        onCancel: @escaping @MainActor () -> Void = {}
    ) {
        self.islandName = islandName
        self._store = State(initialValue: ThemeStudioStore(initial: initialTheme))
        self.onOpenThemePacks = onOpenThemePacks
        self.onSaveCover = onSaveCover
        self.onRefineWithAI = onRefineWithAI
        self.onSave = onSave
        self.onCancel = onCancel
    }

    private var isEnglish: Bool {
        HolmKitL10n.isEnglish()
    }

    private var effectivePreviewIsDark: Bool {
        store.previewIsDarkOverride ?? (systemColorScheme == .dark)
    }

    private var resolvedPreview: HolmResolvedTheme {
        DesignTokens.resolveTheme(store.draft, isDark: effectivePreviewIsDark)
    }

    private var previewAccentContrast: Double {
        HolmRGB.contrastRatio(resolvedPreview.accentRGB, resolvedPreview.effectiveCardRGB)
    }

    public var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    if let customDesign = store.draft.customDesign, !customDesign.isEmpty {
                        customThemeBadgeCard(customDesign)
                    }
                    livePreviewSection
                    styleGallerySection
                    tuningKnobsSection
                    coverGeneratorSection
                    if let error = store.lastError {
                        Text(error)
                            .font(.caption)
                            .foregroundStyle(.red)
                    }
                }
                .padding(20)
            }
            .navigationTitle(isEnglish ? "Theme Studio" : "外观主题")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(isEnglish ? "Cancel" : "取消") {
                        onCancel()
                        dismiss()
                    }
                }
                if let onOpenThemePacks {
                    ToolbarItem(placement: .automatic) {
                        Button {
                            onOpenThemePacks()
                        } label: {
                            Label(isEnglish ? "Theme Packs" : "主题包", systemImage: "swatchpalette")
                        }
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button {
                        Task {
                            if await store.commit(using: onSave) {
                                dismiss()
                            }
                        }
                    } label: {
                        if store.isSaving {
                            ProgressView()
                                .controlSize(.small)
                        } else {
                            Text(isEnglish ? "Save" : "保存")
                        }
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(store.isSaving || !store.isDirty)
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 560, idealWidth: 640, minHeight: 580, idealHeight: 680)
        #endif
    }

    // MARK: - A8 Agent Custom Theme Badge

    private func customThemeBadgeCard(_ design: HolmCustomThemeDesign) -> some View {
        let theme = resolvedPreview
        let swatches: [String] = [
            design.canvasBg,
            design.cardBg,
            design.inkPrimary,
            design.accent,
            design.accentSecondary,
        ].compactMap { $0 }

        return VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Label(
                    isEnglish ? "AI Custom Theme" : "AI 定制主题",
                    systemImage: "sparkles"
                )
                .font(.caption.weight(.semibold))
                .foregroundStyle(theme.accentForegroundColor)
                .padding(.horizontal, 9)
                .padding(.vertical, 4)
                .background(theme.accentColor, in: Capsule())

                Text(design.customThemeName ?? (isEnglish ? "Custom Look" : "专属定制外观"))
                    .font(.headline)
                    .lineLimit(1)

                Spacer(minLength: 8)

                if !swatches.isEmpty {
                    HStack(spacing: 4) {
                        ForEach(Array(swatches.enumerated()), id: \.offset) { _, hex in
                            Circle()
                                .fill(HolmRGB(hex: hex).color)
                                .frame(width: 14, height: 14)
                                .overlay(
                                    Circle()
                                        .strokeBorder(Color.primary.opacity(0.18), lineWidth: 0.7)
                                )
                        }
                    }
                }
            }

            HStack(spacing: 10) {
                if let appearance = design.appearance {
                    Text(appearance.localizedName)
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }
                if store.draft.typography != .auto {
                    Text(store.draft.typography.localizedName)
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }
                if let radius = design.cardRadius {
                    Text(isEnglish ? "Radius \(radius)pt" : "圆角 \(radius)pt")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }
                Spacer(minLength: 4)
                Button(isEnglish ? "Switch to Preset" : "切回预设") {
                    withAnimation(.snappy(duration: 0.2)) {
                        store.clearCustomDesign()
                    }
                }
                .buttonStyle(.bordered)
                .controlSize(.small)

                if let onRefineWithAI {
                    Button {
                        dismiss()
                        onRefineWithAI()
                    } label: {
                        Label(
                            isEnglish ? "Refine with AI" : "让 AI 继续微调",
                            systemImage: "wand.and.stars"
                        )
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                }
            }
        }
        .padding(14)
        .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: 12))
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(Color.accentColor.opacity(0.35), lineWidth: 1)
        )
    }

    // MARK: - Live Preview

    private var livePreviewSection: some View {
        let theme = resolvedPreview
        return VStack(alignment: .leading, spacing: 10) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(isEnglish ? "Live Preview" : "实时预览")
                        .font(.headline)
                    Text(
                        isEnglish
                            ? "Live preview · Reversible anytime in History"
                            : "即时预览，保存后随时可恢复旧版"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }
                Spacer()
                Picker(
                    isEnglish ? "Preview mode" : "预览模式",
                    selection: Binding(
                        get: {
                            if let override = store.previewIsDarkOverride {
                                return override ? 2 : 1
                            }
                            return 0
                        },
                        set: { value in
                            switch value {
                            case 1: store.previewIsDarkOverride = false
                            case 2: store.previewIsDarkOverride = true
                            default: store.previewIsDarkOverride = nil
                            }
                        }
                    )
                ) {
                    Text(isEnglish ? "Auto" : "自动").tag(0)
                    Image(systemName: "sun.max").tag(1)
                    Image(systemName: "moon").tag(2)
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .fixedSize()
            }

            ZStack {
                HolmThemeCanvasBackground(theme: theme)
                VStack(alignment: .leading, spacing: theme.sectionSpacing * 0.75) {
                    if theme.spec.banner != .none {
                        HolmAmbientBannerView(theme: theme)
                    }
                    HStack(alignment: .firstTextBaseline) {
                        Text(islandName)
                            .font(.system(.title3, design: theme.headingFontDesign, weight: store.draft.style == .swissBrutal ? .heavy : .semibold))
                            .foregroundStyle(theme.textPrimaryColor)
                        Spacer()
                        let aaOk = previewAccentContrast >= 4.5
                        Text(String(format: "AA %@ %.1f:1", aaOk ? "✓" : "!", previewAccentContrast))
                            .font(.system(size: 10, weight: .semibold, design: .monospaced))
                            .foregroundStyle(theme.accentForegroundColor)
                            .padding(.horizontal, 7)
                            .padding(.vertical, 3)
                            .background(theme.accentColor, in: Capsule())
                    }

                    HStack(spacing: theme.sectionSpacing * 0.65) {
                        previewMetricTile(
                            theme: theme,
                            label: isEnglish ? "Today" : "今日累计",
                            value: "185",
                            delta: isEnglish ? "On target" : "达标"
                        )
                        previewMiniChartCard(theme: theme)
                    }
                }
                .padding(16)
            }
            .frame(minHeight: 168)
            .clipShape(RoundedRectangle(cornerRadius: 14))
            .overlay(
                RoundedRectangle(cornerRadius: 14)
                    .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
            )
        }
    }

    private func previewMetricTile(
        theme: HolmResolvedTheme,
        label: String,
        value: String,
        delta: String
    ) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label)
                .font(.system(.caption, design: theme.bodyFontDesign))
                .foregroundStyle(theme.textSecondaryColor)
            Text(value)
                .font(.system(.title2, design: store.draft.style == .swissBrutal ? .monospaced : theme.headingFontDesign, weight: .bold).monospacedDigit())
                .foregroundStyle(theme.accentColor)
            Text(delta)
                .font(.system(.caption2, design: theme.bodyFontDesign))
                .foregroundStyle(theme.textTertiaryColor)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(theme.cardPadding)
        .holmThemedCard(theme: theme, radius: theme.radiusMD)
    }

    private func previewMiniChartCard(theme: HolmResolvedTheme) -> some View {
        let bars: [CGFloat] = [0.42, 0.78, 0.56, 0.92, 0.68]
        return HStack(alignment: .bottom, spacing: 6) {
            ForEach(Array(bars.enumerated()), id: \.offset) { idx, ratio in
                RoundedRectangle(cornerRadius: theme.chart.barCornerRadius)
                    .fill(
                        theme.chart.usesMonochromeInk && idx.isMultiple(of: 2)
                            ? theme.textSecondaryColor
                            : theme.accentColor
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: theme.chart.barCornerRadius)
                            .strokeBorder(
                                theme.chart.barBorderWidth > 0 ? theme.textPrimaryColor : .clear,
                                lineWidth: theme.chart.barBorderWidth
                            )
                    )
                    .frame(maxWidth: .infinity)
                    .frame(height: 52 * ratio)
            }
        }
        .frame(maxWidth: .infinity, minHeight: 56, alignment: .bottom)
        .padding(theme.cardPadding)
        .holmThemedCard(theme: theme, radius: theme.radiusMD)
    }

    // MARK: - 12 Curated Style Cards

    private var styleGallerySection: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text(isEnglish ? "Theme Style" : "主题风格")
                    .font(.headline)
                Spacer()
                if store.draft != .default {
                    Button(isEnglish ? "Reset" : "恢复默认") {
                        store.resetToDefault()
                    }
                    .font(.caption)
                }
            }

            let columns = [GridItem(.adaptive(minimum: 158), spacing: 12)]
            LazyVGrid(columns: columns, spacing: 12) {
                ForEach(HolmThemeStyle.allCases) { style in
                    styleCard(style)
                }
            }
        }
    }

    private func styleCard(_ style: HolmThemeStyle) -> some View {
        let isSelected = store.draft.style == style && !store.draft.hasCustomDesign
        let previewSpec = HolmThemeSpec(style: style)
        let theme = DesignTokens.resolveTheme(previewSpec, isDark: effectivePreviewIsDark)

        return Button {
            withAnimation(.snappy(duration: 0.2)) {
                store.selectStyle(style)
            }
        } label: {
            VStack(alignment: .leading, spacing: 8) {
                ZStack {
                    HolmThemeCanvasBackground(theme: theme)
                    HStack(alignment: .bottom, spacing: 5) {
                        VStack(alignment: .leading, spacing: 4) {
                            RoundedRectangle(cornerRadius: 2)
                                .fill(theme.textPrimaryColor)
                                .frame(width: 42, height: 6)
                            RoundedRectangle(cornerRadius: 2)
                                .fill(theme.textSecondaryColor.opacity(0.65))
                                .frame(width: 28, height: 4)
                            HStack(spacing: 3) {
                                ForEach(0..<4, id: \.self) { lvl in
                                    RoundedRectangle(cornerRadius: theme.heatmapCellCornerRadius)
                                        .fill(theme.heatmapLevelColors[lvl + 1])
                                        .frame(width: 6, height: 6)
                                }
                            }
                        }
                        Spacer()
                        ForEach([0.45, 0.9, 0.65], id: \.self) { h in
                            RoundedRectangle(cornerRadius: theme.chart.barCornerRadius)
                                .fill(theme.accentColor)
                                .frame(width: 7, height: 28 * h)
                        }
                    }
                    .padding(8)
                    .holmThemedCard(theme: theme, radius: theme.radiusSM)
                    .padding(10)
                }
                .frame(height: 68)
                .clipShape(RoundedRectangle(cornerRadius: 8))

                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 4) {
                        Text(style.localizedName)
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.primary)
                        Spacer()
                        if isSelected {
                            Image(systemName: "checkmark.circle.fill")
                                .foregroundStyle(Color.accentColor)
                                .font(.caption)
                        }
                    }
                    Text(style.localizedTagline)
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
            .padding(8)
            .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: 12))
            .overlay(
                RoundedRectangle(cornerRadius: 12)
                    .strokeBorder(
                        isSelected ? Color.accentColor : DesignTokens.subtleBorder,
                        lineWidth: isSelected ? 2 : 1
                    )
            )
        }
        .buttonStyle(.plain)
        .accessibilityLabel(style.localizedName)
        .accessibilityAddTraits(isSelected ? .isSelected : [])
    }

    // MARK: - 4 Safe Tuning Knobs + Ambient Banner

    private var tuningKnobsSection: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(isEnglish ? "Fine-Tuning" : "外观微调")
                .font(.headline)

            accentKnobRow

            knobPickerRow(title: isEnglish ? "Surface" : "材质表面") {
                Picker(
                    isEnglish ? "Surface" : "材质表面",
                    selection: Binding(
                        get: { store.draft.surface },
                        set: { store.setSurface($0) }
                    )
                ) {
                    ForEach(HolmThemeSurface.allCases) { item in
                        Text(item.localizedName).tag(item)
                    }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
            }

            knobPickerRow(title: isEnglish ? "Typography" : "字体气质") {
                Picker(
                    isEnglish ? "Typography" : "字体气质",
                    selection: Binding(
                        get: { store.draft.typography },
                        set: { store.setTypography($0) }
                    )
                ) {
                    ForEach(HolmThemeTypography.allCases) { item in
                        Text(item.localizedName).tag(item)
                    }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
            }

            knobPickerRow(title: isEnglish ? "Density" : "布局密度") {
                Picker(
                    isEnglish ? "Density" : "布局密度",
                    selection: Binding(
                        get: { store.draft.density },
                        set: { store.setDensity($0) }
                    )
                ) {
                    ForEach(HolmThemeDensity.allCases) { item in
                        Text(item.localizedName).tag(item)
                    }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
            }

            knobPickerRow(title: isEnglish ? "Ambient Banner" : "氛围头图") {
                Picker(
                    isEnglish ? "Ambient Banner" : "氛围头图",
                    selection: Binding(
                        get: { store.draft.banner },
                        set: { store.setBanner($0) }
                    )
                ) {
                    ForEach(HolmThemeBanner.allCases) { item in
                        Text(item.localizedName).tag(item)
                    }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
            }
        }
        .padding(14)
        .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: 12))
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }

    private var accentKnobRow: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(isEnglish ? "Accent" : "强调色")
                    .font(.subheadline.weight(.medium))
                Spacer()
                if store.draft.style == .einkMono {
                    Text(isEnglish ? "Locked monochrome" : "墨水屏固定黑白")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }
            }

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    Button {
                        store.setAccent(nil)
                    } label: {
                        Text(isEnglish ? "Auto" : "默认")
                            .font(.caption2.weight(.medium))
                            .padding(.horizontal, 9)
                            .padding(.vertical, 5)
                            .background(
                                store.draft.accent == nil ? Color.accentColor.opacity(0.18) : DesignTokens.subtleBorder,
                                in: Capsule()
                            )
                            .overlay(
                                Capsule()
                                    .strokeBorder(store.draft.accent == nil ? Color.accentColor : .clear, lineWidth: 1.5)
                            )
                    }
                    .buttonStyle(.plain)

                    ForEach(HolmThemeSpec.curatedAccents, id: \.self) { name in
                        let pair = DesignTokens.curatedAccentHexPair(named: name, isDark: effectivePreviewIsDark)
                        let selected = store.draft.accent == name
                        Button {
                            store.setAccent(name)
                        } label: {
                            Circle()
                                .fill(HolmRGB(hex: pair.accent).color)
                                .frame(width: 24, height: 24)
                                .overlay(
                                    Circle()
                                        .strokeBorder(.white, lineWidth: selected ? 2 : 0)
                                        .padding(1)
                                )
                                .overlay(
                                    Circle()
                                        .strokeBorder(selected ? Color.primary : Color.primary.opacity(0.14), lineWidth: selected ? 1.5 : 0.7)
                                )
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(name)
                    }
                }
                .padding(.vertical, 2)
            }
            .disabled(store.draft.style == .einkMono)
            .opacity(store.draft.style == .einkMono ? 0.45 : 1.0)
        }
    }

    private var coverGeneratorSection: some View {
        let request = IslandCoverRequest(
            title: islandName,
            themeStyle: store.draft.style,
            accentName: store.draft.accent ?? "blue"
        )
        return VStack(alignment: .leading, spacing: 10) {
            Text(isEnglish ? "Island Cover" : "小岛封面")
                .font(.headline)
            Text(
                isEnglish
                    ? "Create a clean, metadata-free cover locally. No records are ever shared."
                    : "在本地生成干净无元数据的专属封面，绝不会上传任何记录内容。"
            )
            .font(.caption)
            .foregroundStyle(.secondary)

            if let cover = generatedCover {
                #if canImport(UIKit)
                if let previewImg = UIImage(data: cover.thumbJpegBytes) {
                    Image(uiImage: previewImg)
                        .resizable()
                        .scaledToFill()
                        .frame(height: 110)
                        .clipped()
                        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                }
                #elseif canImport(AppKit)
                if let previewImg = NSImage(data: cover.thumbJpegBytes) {
                    Image(nsImage: previewImg)
                        .resizable()
                        .scaledToFill()
                        .frame(height: 110)
                        .clipped()
                        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                }
                #endif
            }

            IslandCoverGeneratorControls(
                request: request,
                hasTier2ImageApi: false,
                onGenerateProcedural: {
                    let cover = LocalVisualGenerator.generateProceduralCover(request: request)
                    generatedCover = cover
                    coverStatusMessage = isEnglish ? "Offline cover ready." : "已生成离线专属封面。"
                    if let onSaveCover {
                        Task {
                            try? await onSaveCover(cover)
                        }
                    }
                },
                onTier1ImageReady: { data in
                    Task {
                        let cover = await LocalVisualGenerator.generateCover(
                            request: request,
                            tier1ImageData: data
                        )
                        generatedCover = cover
                        coverStatusMessage = isEnglish ? "Cover ready." : "封面已生成。"
                        if let onSaveCover {
                            try? await onSaveCover(cover)
                        }
                    }
                }
            )

            if let coverStatusMessage {
                Text(coverStatusMessage)
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(14)
        .background(Color.secondary.opacity(0.06), in: RoundedRectangle(cornerRadius: 14, style: .continuous))
    }

    private func knobPickerRow<Content: View>(
        title: String,
        @ViewBuilder content: () -> Content
    ) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title)
                .font(.subheadline.weight(.medium))
            content()
        }
    }
}
