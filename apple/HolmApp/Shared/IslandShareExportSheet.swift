import HolmKit
import SwiftUI
import UniformTypeIdentifiers
#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// Export and share sheet supporting offline single-file HTML (template vs. archive),
/// `.holm.json` template packages, and the legacy full JSON backup escape hatch.
///
/// Defaults strictly to `.htmlTemplate` (synthetic samples, 0 personal records).
public struct IslandShareExportSheet: View {
    public let islandName: String
    public let islandId: String
    public let preferredLocaleTag: String
    public let initialFormat: IslandShareFormat
    public let openPosterInitially: Bool
    public let blueprintData: BlueprintCardData?
    public let plainTextCard: String?
    public let handlers: IslandShareExportHandlers
    public let onDismiss: () -> Void

    @State private var selectedFormat: IslandShareFormat
    @State private var archiveConfirmed: Bool = false
    @State private var isExporting: Bool = false
    @State private var errorMessage: String?
    @State private var copied: Bool = false
    @State private var copiedPlainText: Bool = false
    @State private var isFileExporterPresented: Bool = false
    @State private var isPosterSheetPresented: Bool = false
    @State private var hasAppliedInitialPoster: Bool = false
    @State private var posterPngData: Data?
    @State private var isPosterExporterPresented: Bool = false

    @State private var lastFormat: IslandShareFormat?
    @State private var lastFileName: String = ""
    @State private var lastContent: String = ""
    @State private var lastByteLen: UInt64 = 0
    @State private var lastRecordCount: UInt64 = 0
    @State private var lastIsHtml: Bool = true
    @State private var lastTempFileURL: URL?

    public init(
        islandName: String,
        islandId: String,
        preferredLocaleTag: String = "zh-Hans",
        initialFormat: IslandShareFormat = .defaultFormat,
        openPosterInitially: Bool = false,
        blueprintData: BlueprintCardData? = nil,
        plainTextCard: String? = nil,
        handlers: IslandShareExportHandlers,
        onDismiss: @escaping () -> Void
    ) {
        self.islandName = islandName
        self.islandId = islandId
        self.preferredLocaleTag = preferredLocaleTag
        self.initialFormat = initialFormat
        self.openPosterInitially = openPosterInitially
        self.blueprintData = blueprintData
        self.plainTextCard = plainTextCard
        self.handlers = handlers
        self.onDismiss = onDismiss
        self._selectedFormat = State(initialValue: initialFormat)
    }

    private var isEnglish: Bool {
        preferredLocaleTag.lowercased().hasPrefix("en")
    }

    private var hasGeneratedCurrentFormat: Bool {
        !lastContent.isEmpty && lastFormat == selectedFormat
    }

    private var expectedDefaultFileName: String {
        switch selectedFormat {
        case .htmlTemplate:
            return "\(islandId)-template.html"
        case .htmlFullArchive:
            return "\(islandId)-archive.html"
        case .packageJson:
            return "\(islandId).holm.json"
        case .rawJsonBackup:
            return "\(islandId)-backup.json"
        }
    }

    private var canGenerate: Bool {
        !isExporting && (!selectedFormat.requiresPrivacyConfirmation || archiveConfirmed)
    }

    public var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: DesignTokens.Spacing.lg) {
                formatPickerSection

                if selectedFormat.requiresPrivacyConfirmation {
                    privacyWarningBanner
                } else {
                    safeTemplateBanner
                }

                if let errorMessage {
                    errorBanner(errorMessage)
                }

                if hasGeneratedCurrentFormat {
                    generatedPreviewCard
                } else {
                    pendingActionCard
                }

                Spacer(minLength: 0)

                footerBar
            }
            .padding(DesignTokens.Spacing.lg)
            .background(DesignTokens.surfaceBackground)
            .navigationTitle(isEnglish ? "Share & Export · \(islandName)" : "分享与导出 · \(islandName)")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(isEnglish ? "Close" : "关闭", action: onDismiss)
                }
                if blueprintData != nil {
                    ToolbarItem(placement: .primaryAction) {
                        Button {
                            isPosterSheetPresented = true
                        } label: {
                            Label(
                                isEnglish ? "Blueprint Poster" : "创意蓝图海报",
                                systemImage: "qrcode.viewfinder"
                            )
                        }
                    }
                }
            }
            .sheet(isPresented: $isPosterSheetPresented) {
                if let blueprintData {
                    blueprintPosterSheet(blueprintData)
                }
            }
            .fileExporter(
                isPresented: $isPosterExporterPresented,
                document: ExportBinaryDocument(data: posterPngData ?? Data()),
                contentType: .png,
                defaultFilename: "\(islandId)-blueprint.png"
            ) { result in
                if case .failure(let error) = result {
                    errorMessage = error.localizedDescription
                }
            }
            .fileExporter(
                isPresented: $isFileExporterPresented,
                document: ExportTextDocument(content: lastContent),
                contentType: lastIsHtml ? .html : .json,
                defaultFilename: lastFileName.isEmpty ? expectedDefaultFileName : lastFileName
            ) { result in
                if case .failure(let error) = result {
                    errorMessage = error.localizedDescription
                }
            }
            .onChange(of: selectedFormat) { _, newValue in
                errorMessage = nil
                copied = false
                if !newValue.requiresPrivacyConfirmation {
                    archiveConfirmed = false
                }
                if !newValue.requiresPrivacyConfirmation {
                    Task {
                        await generateExport(for: newValue)
                    }
                } else {
                    clearGeneratedPayload()
                }
            }
            .task {
                if openPosterInitially, !hasAppliedInitialPoster, blueprintData != nil {
                    hasAppliedInitialPoster = true
                    isPosterSheetPresented = true
                }
                if !selectedFormat.requiresPrivacyConfirmation {
                    await generateExport(for: selectedFormat)
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 540, minHeight: 460)
        #endif
    }

    private var formatPickerSection: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            Text(isEnglish ? "Export Format" : "导出格式")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(.secondary)

            Picker(
                isEnglish ? "Export Format" : "导出格式",
                selection: $selectedFormat
            ) {
                Text(isEnglish ? "HTML Template" : "HTML 模板")
                    .tag(IslandShareFormat.htmlTemplate)
                Text(isEnglish ? "HTML Archive" : "HTML 归档")
                    .tag(IslandShareFormat.htmlFullArchive)
                Text(".holm.json")
                    .tag(IslandShareFormat.packageJson)
                Text(isEnglish ? "JSON Backup" : "全量 JSON")
                    .tag(IslandShareFormat.rawJsonBackup)
            }
            .pickerStyle(.segmented)
            .labelsHidden()

            Text(formatDescription(selectedFormat))
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private var safeTemplateBanner: some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            Image(systemName: "checkmark.shield.fill")
                .foregroundStyle(DesignTokens.toneColor(.positive))
            Text(
                isEnglish
                    ? "Zero personal records included. Safe to share publicly."
                    : "不含任何真实个人记录，可安全公开分享。"
            )
            .font(.subheadline)
            .foregroundStyle(.primary)
            Spacer(minLength: 0)
        }
        .padding(DesignTokens.Spacing.md)
        .background(
            DesignTokens.toneColor(.positive).opacity(0.09),
            in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
        )
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(DesignTokens.toneColor(.positive).opacity(0.2), lineWidth: 1)
        )
    }

    private var privacyWarningBanner: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack(alignment: .top, spacing: DesignTokens.Spacing.sm) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .foregroundStyle(DesignTokens.toneColor(.warning))
                    .padding(.top, 1)
                Text(
                    selectedFormat == .htmlFullArchive
                        ? (isEnglish
                            ? "This file includes real local records in static HTML. Do not upload it publicly. Embedded #holm-spec excludes records."
                            : "生成的文件包含真实本地记录，请勿公开上传。内嵌 #holm-spec 不含个人记录。")
                        : (isEnglish
                            ? "Full backup JSON contains all revisions and real local records. Store securely."
                            : "全量备份 JSON 包含全部历史版本与真实本地记录，请妥善保存。")
                )
                .font(.subheadline)
                .foregroundStyle(.primary)
                .fixedSize(horizontal: false, vertical: true)
            }

            Toggle(
                isOn: $archiveConfirmed
            ) {
                Text(
                    isEnglish
                        ? "I understand this file contains real local records"
                        : "我已知晓此文件包含真实本地记录"
                )
                .font(.caption.weight(.medium))
            }
            #if os(macOS)
            .toggleStyle(.checkbox)
            #endif
        }
        .padding(DesignTokens.Spacing.md)
        .background(
            DesignTokens.toneColor(.warning).opacity(0.10),
            in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
        )
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(DesignTokens.toneColor(.warning).opacity(0.26), lineWidth: 1)
        )
    }

    private func errorBanner(_ message: String) -> some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            Image(systemName: "xmark.octagon.fill")
                .foregroundStyle(DesignTokens.toneColor(.critical))
            Text(message)
                .font(.caption)
                .foregroundStyle(.primary)
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
            Button(isEnglish ? "Retry" : "重试") {
                Task {
                    await generateExport(for: selectedFormat)
                }
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
        }
        .padding(DesignTokens.Spacing.md)
        .background(
            DesignTokens.toneColor(.critical).opacity(0.08),
            in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
        )
    }

    private var pendingActionCard: some View {
        VStack(alignment: .center, spacing: DesignTokens.Spacing.md) {
            if isExporting {
                ProgressView()
                Text(isEnglish ? "Generating offline file…" : "正在离线生成文件…")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            } else {
                Image(systemName: selectedFormat.isHtml ? "doc.richtext" : "curlybraces")
                    .font(.system(size: 28))
                    .foregroundStyle(.secondary)
                Text(
                    selectedFormat.requiresPrivacyConfirmation && !archiveConfirmed
                        ? (isEnglish
                            ? "Confirm privacy notice above to generate this file."
                            : "请先勾选上方隐私确认后再生成文件。")
                        : (isEnglish
                            ? "Ready to generate \(expectedDefaultFileName)."
                            : "点击下方按钮生成 \(expectedDefaultFileName)。")
                )
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
            }
        }
        .frame(maxWidth: .infinity, minHeight: 160)
        .padding(DesignTokens.Spacing.lg)
        .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }

    private var generatedPreviewCard: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.md) {
            HStack(spacing: DesignTokens.Spacing.md) {
                Image(systemName: lastIsHtml ? "safari" : "doc.text")
                    .font(.title2)
                    .foregroundStyle(.tint)
                    .frame(width: 40, height: 40)
                    .background(.tint.opacity(0.10), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))

                VStack(alignment: .leading, spacing: 2) {
                    Text(lastFileName)
                        .font(.headline)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    HStack(spacing: DesignTokens.Spacing.sm) {
                        Text(HtmlExportResult.formatByteCount(lastByteLen))
                            .monospacedDigit()
                        Text("·")
                        if selectedFormat == .rawJsonBackup {
                            Text(isEnglish ? "Full backup" : "含全量历史与记录")
                        } else {
                            Text(
                                isEnglish
                                    ? "\(lastRecordCount) real records"
                                    : "\(lastRecordCount) 条真实记录"
                            )
                            .monospacedDigit()
                        }
                    }
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }

                Spacer(minLength: 0)
            }

            Divider()

            HStack(spacing: DesignTokens.Spacing.sm) {
                #if os(macOS)
                if lastIsHtml {
                    Button {
                        openInBrowser()
                    } label: {
                        Label(isEnglish ? "Preview" : "浏览器预览", systemImage: "safari")
                    }
                    .buttonStyle(.bordered)
                }

                Button {
                    revealInFinder()
                } label: {
                    Label(isEnglish ? "Reveal in Finder" : "在访达中显示", systemImage: "folder")
                }
                .buttonStyle(.bordered)
                #endif

                if let plainTextCard, !plainTextCard.isEmpty {
                    Button {
                        copyToClipboard(plainTextCard)
                        copiedPlainText = true
                    } label: {
                        Label(
                            copiedPlainText
                                ? (isEnglish ? "Text Copied" : "已复制文字")
                                : (isEnglish ? "Copy Text Card" : "复制纯文本"),
                            systemImage: copiedPlainText ? "checkmark" : "text.alignleft"
                        )
                    }
                    .buttonStyle(.bordered)
                }

                Button {
                    copyToClipboard(lastContent)
                    copied = true
                } label: {
                    Label(
                        copied ? (isEnglish ? "Copied" : "已复制") : (isEnglish ? "Copy" : "复制"),
                        systemImage: copied ? "checkmark" : "doc.on.doc"
                    )
                }
                .buttonStyle(.bordered)

                if let tempURL = lastTempFileURL {
                    ShareLink(item: tempURL) {
                        Label(isEnglish ? "Share" : "分享", systemImage: "square.and.arrow.up")
                    }
                    .buttonStyle(.bordered)
                }

                Spacer(minLength: 0)
            }
        }
        .padding(DesignTokens.Spacing.lg)
        .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }

    private var footerBar: some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            Text(
                isEnglish
                    ? "100% offline · zero network requests"
                    : "全程本地离线生成 · 零网络请求"
            )
            .font(.caption)
            .foregroundStyle(.secondary)

            Spacer(minLength: 0)

            if hasGeneratedCurrentFormat {
                Button {
                    isFileExporterPresented = true
                } label: {
                    Label(isEnglish ? "Save File…" : "存储文件…", systemImage: "square.and.arrow.down")
                }
                .buttonStyle(.borderedProminent)
            } else {
                Button {
                    Task {
                        await generateExport(for: selectedFormat)
                    }
                } label: {
                    if isExporting {
                        ProgressView()
                            .controlSize(.small)
                    } else {
                        Text(
                            selectedFormat.requiresPrivacyConfirmation
                                ? (isEnglish ? "Confirm & Generate" : "确认并生成")
                                : (isEnglish ? "Generate File" : "生成文件")
                        )
                    }
                }
                .buttonStyle(.borderedProminent)
                .disabled(!canGenerate)
            }
        }
    }

    private func formatDescription(_ format: IslandShareFormat) -> String {
        switch format {
        case .htmlTemplate:
            return isEnglish
                ? "Single-file offline HTML with synthetic sample data and embedded #holm-spec for round-trip import."
                : "单文件离线 HTML（含合成示例数据与可反向导入的 #holm-spec 结构定义）。"
        case .htmlFullArchive:
            return isEnglish
                ? "Single-file offline HTML displaying active real records statically. Supports dark mode and PDF printing."
                : "单文件离线 HTML，静态展示当前活跃真实记录，支持浅深色切换与打印导出 PDF。"
        case .packageJson:
            return isEnglish
                ? "Clean .holm.json template package sharing the exact same schema as HTML #holm-spec."
                : "纯净 .holm.json 模板包，与离线 HTML 内嵌结构完全同构，不含真实记录。"
        case .rawJsonBackup:
            return isEnglish
                ? "Raw escape-hatch JSON export containing all revisions and real local records."
                : "原始逃生舱 JSON 导出，包含全部历史修订与真实本地记录。"
        }
    }

    private func clearGeneratedPayload() {
        lastFormat = nil
        lastFileName = ""
        lastContent = ""
        lastByteLen = 0
        lastRecordCount = 0
        lastTempFileURL = nil
    }

    @MainActor
    private func generateExport(for format: IslandShareFormat) async {
        guard !isExporting else { return }
        if format.requiresPrivacyConfirmation && !archiveConfirmed {
            return
        }

        isExporting = true
        errorMessage = nil
        copied = false
        defer { isExporting = false }

        do {
            switch format {
            case .htmlTemplate:
                let result = try await handlers.exportHtml(.templateSynthetic, preferredLocaleTag)
                applyResult(
                    format: format,
                    fileName: result.suggestedFileName,
                    content: result.htmlContent,
                    byteLen: result.byteLen,
                    recordCount: 0,
                    isHtml: true
                )
            case .htmlFullArchive:
                let result = try await handlers.exportHtml(.fullArchive, preferredLocaleTag)
                applyResult(
                    format: format,
                    fileName: result.suggestedFileName,
                    content: result.htmlContent,
                    byteLen: result.byteLen,
                    recordCount: result.includedRecordCount,
                    isHtml: true
                )
            case .packageJson:
                let json = try await handlers.exportPackageJson()
                applyResult(
                    format: format,
                    fileName: "\(islandId).holm.json",
                    content: json,
                    byteLen: UInt64(json.utf8.count),
                    recordCount: 0,
                    isHtml: false
                )
            case .rawJsonBackup:
                let json = try await handlers.exportRawJsonBackup()
                applyResult(
                    format: format,
                    fileName: "\(islandId)-backup.json",
                    content: json,
                    byteLen: UInt64(json.utf8.count),
                    recordCount: 0,
                    isHtml: false
                )
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    @MainActor
    private func applyResult(
        format: IslandShareFormat,
        fileName: String,
        content: String,
        byteLen: UInt64,
        recordCount: UInt64,
        isHtml: Bool
    ) {
        lastFormat = format
        lastFileName = fileName
        lastContent = content
        lastByteLen = byteLen
        lastRecordCount = recordCount
        lastIsHtml = isHtml
        lastTempFileURL = writeTempFile(fileName: fileName, content: content)
    }

    private func writeTempFile(fileName: String, content: String) -> URL? {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("HolmExports", isDirectory: true)
        do {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            let url = dir.appendingPathComponent(fileName)
            try Data(content.utf8).write(to: url, options: .atomic)
            return url
        } catch {
            return nil
        }
    }

    #if os(macOS)
    private func openInBrowser() {
        guard let url = lastTempFileURL ?? writeTempFile(fileName: lastFileName, content: lastContent) else {
            return
        }
        NSWorkspace.shared.open(url)
    }

    private func revealInFinder() {
        guard let url = lastTempFileURL ?? writeTempFile(fileName: lastFileName, content: lastContent) else {
            return
        }
        NSWorkspace.shared.activateFileViewerSelecting([url])
    }
    #endif

    private func blueprintPosterSheet(_ data: BlueprintCardData) -> some View {
        NavigationStack {
            VStack(spacing: DesignTokens.Spacing.md) {
                BlueprintPosterView(data: data, isEnglish: isEnglish)
                    .scaleEffect(0.28)
                    .frame(width: 302, height: 403)
                    .clipShape(RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
                    .overlay(
                        RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                            .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
                    )

                Text(data.tier.badgeText(isEnglish: isEnglish))
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)

                HStack(spacing: DesignTokens.Spacing.sm) {
                    Button {
                        copyToClipboard(data.clipboardPayload)
                        copied = true
                    } label: {
                        Label(
                            copied
                                ? (isEnglish ? "Copied" : "已复制")
                                : (isEnglish ? "Copy Link / Text" : "复制深链 / 文本"),
                            systemImage: copied ? "checkmark" : "doc.on.doc"
                        )
                    }
                    .buttonStyle(.bordered)

                    Button {
                        posterPngData = BlueprintPosterRenderer.renderPNG(data: data, isEnglish: isEnglish)
                        if posterPngData != nil {
                            isPosterExporterPresented = true
                        }
                    } label: {
                        Label(isEnglish ? "Save PNG…" : "保存海报 PNG…", systemImage: "square.and.arrow.down")
                    }
                    .buttonStyle(.borderedProminent)
                }
            }
            .padding(DesignTokens.Spacing.lg)
            .navigationTitle(isEnglish ? "Blueprint Poster" : "创意蓝图海报")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(isEnglish ? "Done" : "完成") {
                        isPosterSheetPresented = false
                    }
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 420, minHeight: 540)
        #endif
    }

    private func copyToClipboard(_ text: String) {
        #if os(macOS)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        #else
        UIPasteboard.general.string = text
        #endif
    }
}

private struct ExportTextDocument: FileDocument {
    static var readableContentTypes: [UTType] { [.html, .json, .plainText] }
    var content: String

    init(content: String) {
        self.content = content
    }

    init(configuration: ReadConfiguration) throws {
        guard let data = configuration.file.regularFileContents,
              let text = String(data: data, encoding: .utf8)
        else {
            throw CocoaError(.fileReadCorruptFile)
        }
        content = text
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: Data(content.utf8))
    }
}

private struct ExportBinaryDocument: FileDocument {
    static var readableContentTypes: [UTType] { [.png] }
    var data: Data

    init(data: Data) {
        self.data = data
    }

    init(configuration: ReadConfiguration) throws {
        guard let raw = configuration.file.regularFileContents else {
            throw CocoaError(.fileReadCorruptFile)
        }
        data = raw
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: data)
    }
}
