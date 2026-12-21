import HolmKit
import SwiftUI
import UniformTypeIdentifiers

/// Supported input source kinds for the "drop real data -> 10s island" sheet.
public enum DropDataSourceFormat: String, CaseIterable, Sendable, Equatable {
    case auto
    case csv
    case tsv
    case jsonArray
    case markdownFolder
}

/// Human-readable summary of one inferred field (never displays bare `snake_case`).
public struct DropInferredFieldItem: Identifiable, Sendable, Equatable {
    public var id: String { fieldName }
    public let fieldName: String
    public let displayLabel: String
    public let fieldTypeLabel: String
    public let sampleValues: [String]

    public init(
        fieldName: String,
        displayLabel: String,
        fieldTypeLabel: String,
        sampleValues: [String]
    ) {
        self.fieldName = fieldName
        self.displayLabel = displayLabel
        self.fieldTypeLabel = fieldTypeLabel
        self.sampleValues = sampleValues
    }
}

/// One row shown in the live preview table (up to 20 rows, keyed by original human header).
public struct DropPreviewRowItem: Identifiable, Sendable, Equatable {
    public var id: UInt32 { rowIndex }
    public let rowIndex: UInt32
    public let displayCells: [String: String]

    public init(rowIndex: UInt32, displayCells: [String: String]) {
        self.rowIndex = rowIndex
        self.displayCells = displayCells
    }
}

/// Preview snapshot returned by the zero-network Rust schema inference engine (0 DB writes).
public struct DropDataPreviewPayload: Sendable, Equatable {
    public let detectedFormat: DropDataSourceFormat
    public let suggestedName: String
    public let suggestedTheme: String
    public let suggestedPrimitive: String
    public let rowCount: UInt32
    public let columnHeaders: [String]
    public let fields: [DropInferredFieldItem]
    public let previewRows: [DropPreviewRowItem]
    public let warnings: [String]

    public init(
        detectedFormat: DropDataSourceFormat,
        suggestedName: String,
        suggestedTheme: String,
        suggestedPrimitive: String,
        rowCount: UInt32,
        columnHeaders: [String],
        fields: [DropInferredFieldItem],
        previewRows: [DropPreviewRowItem],
        warnings: [String]
    ) {
        self.detectedFormat = detectedFormat
        self.suggestedName = suggestedName
        self.suggestedTheme = suggestedTheme
        self.suggestedPrimitive = suggestedPrimitive
        self.rowCount = rowCount
        self.columnHeaders = columnHeaders
        self.fields = fields
        self.previewRows = previewRows
        self.warnings = warnings
    }
}

/// Source payload passed from the sheet to the decoupled engine callbacks.
public enum DropDataInput: Sendable, Equatable {
    case bytes(Data, format: DropDataSourceFormat, titleHint: String?)
    case markdownFolder(path: String)
}

/// Result emitted once the new island and its rows are committed atomically.
public struct DropDataCommitOutcome: Sendable, Equatable {
    public let islandId: String
    public let islandName: String
    public let insertedCount: UInt32
    public let warnings: [String]

    public init(islandId: String, islandName: String, insertedCount: UInt32, warnings: [String]) {
        self.islandId = islandId
        self.islandName = islandName
        self.insertedCount = insertedCount
        self.warnings = warnings
    }
}

/// Decoupled callback closures for Integrator wiring against `HolmEngine`.
public struct DataToIslandDropCallbacks: Sendable {
    public let preview: @Sendable (
        _ input: DropDataInput,
        _ themeOverride: String?,
        _ primitiveOverride: String?,
        _ islandNameOverride: String?
    ) async throws -> DropDataPreviewPayload

    public let commit: @Sendable (
        _ input: DropDataInput,
        _ themeOverride: String?,
        _ primitiveOverride: String?,
        _ islandNameOverride: String?
    ) async throws -> DropDataCommitOutcome

    public init(
        preview: @escaping @Sendable (
            _ input: DropDataInput,
            _ themeOverride: String?,
            _ primitiveOverride: String?,
            _ islandNameOverride: String?
        ) async throws -> DropDataPreviewPayload,
        commit: @escaping @Sendable (
            _ input: DropDataInput,
            _ themeOverride: String?,
            _ primitiveOverride: String?,
            _ islandNameOverride: String?
        ) async throws -> DropDataCommitOutcome
    ) {
        self.preview = preview
        self.commit = commit
    }
}

private struct DropThemeOption: Identifiable, Sendable {
    let id: String
    let labelZh: String
    let labelEn: String
}

private struct DropPrimitiveOption: Identifiable, Sendable {
    let id: String
    let labelZh: String
    let labelEn: String
}

private let kDropThemeOptions: [DropThemeOption] = [
    .init(id: "native", labelZh: "原声极简", labelEn: "Native"),
    .init(id: "swiss_brutal", labelZh: "波普野兽派", labelEn: "Swiss Brutal"),
    .init(id: "editorial_paper", labelZh: "纸墨志", labelEn: "Editorial Paper"),
    .init(id: "cyber_telemetry", labelZh: "暗夜遥测", labelEn: "Cyber Telemetry"),
    .init(id: "bento_glass", labelZh: "柔光玻璃", labelEn: "Bento Glass"),
    .init(id: "eink_mono", labelZh: "墨水屏", labelEn: "E-Ink Mono"),
    .init(id: "washi_journal", labelZh: "和纸手账", labelEn: "Washi Journal"),
    .init(id: "retro_arcade", labelZh: "复古掌机", labelEn: "Retro Arcade"),
    .init(id: "film_studio", labelZh: "胶片暗房", labelEn: "Film Studio"),
    .init(id: "botanical_zen", labelZh: "森系茶室", labelEn: "Botanical Zen"),
    .init(id: "blueprint_arch", labelZh: "建筑蓝图", labelEn: "Blueprint"),
    .init(id: "warm_clay", labelZh: "温润陶瓷", labelEn: "Warm Clay"),
]

private let kDropPrimitiveOptions: [DropPrimitiveOption] = [
    .init(id: "kanban_board", labelZh: "看板", labelEn: "Board"),
    .init(id: "timeline", labelZh: "时间线", labelEn: "Timeline"),
    .init(id: "heatmap_grid", labelZh: "活跃热力图", labelEn: "Heatmap"),
    .init(id: "cover_shelf", labelZh: "封面书架", labelEn: "Shelf"),
    .init(id: "chart", labelZh: "图表总览", labelEn: "Chart"),
    .init(id: "metric_grid", labelZh: "指标卡片", labelEn: "Metrics"),
    .init(id: "list", labelZh: "清晰列表", labelEn: "List"),
]

/// Apple-native sheet for "drop real data -> 10s island" with live preview (first 20 rows),
/// human-readable headers (zero bare field names), and instant theme/view switching.
public struct DataToIslandDropSheet: View {
    public let callbacks: DataToIslandDropCallbacks
    public let onCreated: (DropDataCommitOutcome) -> Void
    public let onDismiss: () -> Void

    @State private var activeInput: DropDataInput?
    @State private var previewPayload: DropDataPreviewPayload?
    @State private var islandNameDraft = ""
    @State private var selectedTheme = "native"
    @State private var selectedPrimitive = "list"
    @State private var isDropTargeted = false
    @State private var isImporterPresented = false
    @State private var isFolderImporterPresented = false
    @State private var isBusy = false
    @State private var errorMessage: String?

    public init(
        callbacks: DataToIslandDropCallbacks,
        onCreated: @escaping (DropDataCommitOutcome) -> Void,
        onDismiss: @escaping () -> Void
    ) {
        self.callbacks = callbacks
        self.onCreated = onCreated
        self.onDismiss = onDismiss
    }

    private var isEnglish: Bool {
        HolmKitL10n.isEnglish()
    }

    private var allowedFileTypes: [UTType] {
        var types: [UTType] = [.commaSeparatedText, .tabSeparatedText, .json, .plainText]
        if let md = UTType(filenameExtension: "md") {
            types.append(md)
        }
        return types
    }

    public var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: DesignTokens.Spacing.lg) {
                    dropZoneCard

                    if let errorMessage {
                        feedbackCard(text: errorMessage, isError: true)
                    }

                    if let preview = previewPayload {
                        configSection(preview: preview)
                        if !preview.warnings.isEmpty {
                            warningsSection(preview.warnings)
                        }
                        fieldChipsSection(preview.fields)
                        previewTableSection(preview)
                    }
                }
                .padding(DesignTokens.Spacing.lg)
            }
            .background(DesignTokens.surfaceBackground)
            .navigationTitle(isEnglish ? "Data to Island" : "数据一键成岛")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(isEnglish ? "Cancel" : "取消", action: onDismiss)
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(isEnglish ? "Create Island" : "创建小岛") {
                        commitIsland()
                    }
                    .disabled(activeInput == nil || previewPayload == nil || isBusy)
                    .buttonStyle(.borderedProminent)
                }
            }
            .fileImporter(
                isPresented: $isImporterPresented,
                allowedContentTypes: allowedFileTypes,
                allowsMultipleSelection: false
            ) { result in
                handleFileSelection(result, isFolder: false)
            }
            .fileImporter(
                isPresented: $isFolderImporterPresented,
                allowedContentTypes: [.folder],
                allowsMultipleSelection: false
            ) { result in
                handleFileSelection(result, isFolder: true)
            }
        }
        #if os(macOS)
        .frame(minWidth: 720, minHeight: 560)
        #endif
    }

    private var dropZoneCard: some View {
        VStack(spacing: DesignTokens.Spacing.md) {
            Image(systemName: "tray.and.arrow.down.fill")
                .font(.system(size: 32, weight: .medium))
                .foregroundStyle(isDropTargeted ? Color.accentColor : Color.secondary)

            Text(
                isEnglish
                    ? "Drop a CSV, TSV, JSON file, or Markdown folder"
                    : "拖入 CSV、TSV、JSON 文件，或 Markdown 笔记文件夹"
            )
            .font(.headline)
            .multilineTextAlignment(.center)

            Text(
                isEnglish
                    ? "Analyzed 100% locally. No API key needed. Preview before creating."
                    : "全程本机解析，无需密钥；预览确认后才会写入数据库。"
            )
            .font(.subheadline)
            .foregroundStyle(.secondary)
            .multilineTextAlignment(.center)

            HStack(spacing: DesignTokens.Spacing.sm) {
                Button {
                    isImporterPresented = true
                } label: {
                    Label(isEnglish ? "Choose File" : "选择数据文件", systemImage: "doc.badge.plus")
                }
                .buttonStyle(.borderedProminent)

                Button {
                    isFolderImporterPresented = true
                } label: {
                    Label(isEnglish ? "Choose Notes Folder" : "选择笔记文件夹", systemImage: "folder")
                }
                .buttonStyle(.bordered)
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, DesignTokens.Spacing.xl)
        .padding(.horizontal, DesignTokens.Spacing.lg)
        .background(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.lg, style: .continuous)
                .fill(DesignTokens.cardBackground)
        )
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.lg, style: .continuous)
                .strokeBorder(
                    isDropTargeted ? Color.accentColor : DesignTokens.subtleBorder,
                    style: StrokeStyle(lineWidth: isDropTargeted ? 2 : 1, dash: [6, 4])
                )
        )
        .onDrop(of: [.fileURL], isTargeted: $isDropTargeted) { providers in
            handleDrop(providers: providers)
        }
    }

    private func configSection(preview: DropDataPreviewPayload) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.md) {
            HStack {
                Text(isEnglish ? "Island Setup" : "小岛预览设置")
                    .font(.headline)
                Spacer()
                Text(
                    isEnglish
                        ? "\(preview.rowCount) rows detected"
                        : "共识别 \(preview.rowCount) 条记录"
                )
                .font(.caption)
                .foregroundStyle(.secondary)
            }

            HStack(spacing: DesignTokens.Spacing.md) {
                VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
                    Text(isEnglish ? "Name" : "小岛名称")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    TextField(isEnglish ? "Island name" : "输入小岛名称", text: $islandNameDraft)
                        .textFieldStyle(.roundedBorder)
                        .onSubmit { refreshPreview() }
                }

                VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
                    Text(isEnglish ? "Theme" : "视觉主题")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    Picker(
                        isEnglish ? "Theme" : "视觉主题",
                        selection: Binding(
                            get: { selectedTheme },
                            set: { newVal in
                                selectedTheme = newVal
                                refreshPreview()
                            }
                        )
                    ) {
                        ForEach(kDropThemeOptions) { option in
                            Text(isEnglish ? option.labelEn : option.labelZh).tag(option.id)
                        }
                    }
                    .labelsHidden()
                }

                VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
                    Text(isEnglish ? "Primary View" : "主视图样式")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    Picker(
                        isEnglish ? "Primary View" : "主视图样式",
                        selection: Binding(
                            get: { selectedPrimitive },
                            set: { newVal in
                                selectedPrimitive = newVal
                                refreshPreview()
                            }
                        )
                    ) {
                        ForEach(kDropPrimitiveOptions) { option in
                            Text(isEnglish ? option.labelEn : option.labelZh).tag(option.id)
                        }
                    }
                    .labelsHidden()
                }
            }
        }
        .padding(DesignTokens.Spacing.md)
        .background(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md, style: .continuous)
                .fill(DesignTokens.cardBackground)
        )
    }

    private func fieldChipsSection(_ fields: [DropInferredFieldItem]) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            Text(isEnglish ? "Detected Columns" : "识别到的列")
                .font(.subheadline.weight(.semibold))

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: DesignTokens.Spacing.sm) {
                    ForEach(fields) { field in
                        HStack(spacing: DesignTokens.Spacing.xs) {
                            Text(field.displayLabel)
                                .font(.caption.weight(.medium))
                            Text(Self.localizedFieldType(field.fieldTypeLabel, isEnglish: isEnglish))
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(
                            Capsule(style: .continuous)
                                .fill(DesignTokens.cardBackground)
                        )
                        .overlay(
                            Capsule(style: .continuous)
                                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
                        )
                    }
                }
            }
        }
    }

    private func previewTableSection(_ preview: DropDataPreviewPayload) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack {
                Text(isEnglish ? "Live Data Preview" : "实时数据预览")
                    .font(.subheadline.weight(.semibold))
                Spacer()
                Text(
                    isEnglish
                        ? "Showing first \(preview.previewRows.count) rows"
                        : "展示前 \(preview.previewRows.count) 行"
                )
                .font(.caption)
                .foregroundStyle(.secondary)
            }

            ScrollView(.horizontal, showsIndicators: true) {
                VStack(alignment: .leading, spacing: 0) {
                    // Header row using exact human-readable column labels (zero bare field names).
                    HStack(spacing: 0) {
                        Text("#")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.secondary)
                            .frame(width: 40, alignment: .leading)
                            .padding(.vertical, 8)
                            .padding(.horizontal, 8)
                        ForEach(preview.columnHeaders, id: \.self) { header in
                            Text(header)
                                .font(.caption.weight(.semibold))
                                .frame(width: 140, alignment: .leading)
                                .lineLimit(1)
                                .padding(.vertical, 8)
                                .padding(.horizontal, 8)
                        }
                    }
                    .background(Color.primary.opacity(0.05))

                    ForEach(preview.previewRows) { row in
                        Divider()
                        HStack(spacing: 0) {
                            Text("\(row.rowIndex)")
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(.secondary)
                                .frame(width: 40, alignment: .leading)
                                .padding(.vertical, 7)
                                .padding(.horizontal, 8)
                            ForEach(preview.columnHeaders, id: \.self) { header in
                                Text(row.displayCells[header] ?? "")
                                    .font(.caption)
                                    .frame(width: 140, alignment: .leading)
                                    .lineLimit(1)
                                    .padding(.vertical, 7)
                                    .padding(.horizontal, 8)
                            }
                        }
                    }
                }
            }
            .background(
                RoundedRectangle(cornerRadius: DesignTokens.Radius.md, style: .continuous)
                    .fill(DesignTokens.cardBackground)
            )
            .overlay(
                RoundedRectangle(cornerRadius: DesignTokens.Radius.md, style: .continuous)
                    .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
            )
        }
    }

    private func warningsSection(_ warnings: [String]) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
            ForEach(warnings, id: \.self) { warning in
                feedbackCard(text: warning, isError: false)
            }
        }
    }

    private func feedbackCard(text: String, isError: Bool) -> some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            Image(systemName: isError ? "exclamationmark.triangle.fill" : "info.circle.fill")
                .foregroundStyle(isError ? Color.red : Color.orange)
            Text(text)
                .font(.caption)
                .foregroundStyle(.primary)
            Spacer(minLength: 0)
        }
        .padding(DesignTokens.Spacing.sm)
        .background(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm, style: .continuous)
                .fill((isError ? Color.red : Color.orange).opacity(0.1))
        )
    }

    private func handleDrop(providers: [NSItemProvider]) -> Bool {
        guard let provider = providers.first(where: {
            $0.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier)
        }) else {
            return false
        }
        provider.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { item, _ in
            guard let data = item as? Data,
                  let url = URL(dataRepresentation: data, relativeTo: nil)
            else {
                return
            }
            Task { @MainActor in
                loadURL(url)
            }
        }
        return true
    }

    private func handleFileSelection(_ result: Result<[URL], Error>, isFolder: Bool) {
        switch result {
        case .success(let urls):
            guard let url = urls.first else { return }
            loadURL(url, forcedFolder: isFolder)
        case .failure(let error):
            errorMessage = error.localizedDescription
        }
    }

    private func loadURL(_ url: URL, forcedFolder: Bool = false) {
        let accessed = url.startAccessingSecurityScopedResource()
        defer {
            if accessed {
                url.stopAccessingSecurityScopedResource()
            }
        }
        var isDir: ObjCBool = false
        let exists = FileManager.default.fileExists(atPath: url.path, isDirectory: &isDir)
        if forcedFolder || (exists && isDir.boolValue) {
            let input = DropDataInput.markdownFolder(path: url.path)
            activeInput = input
            runPreview(input: input, useOverrides: false)
            return
        }
        do {
            let data = try Data(contentsOf: url)
            let ext = url.pathExtension.lowercased()
            let format: DropDataSourceFormat = switch ext {
            case "csv": .csv
            case "tsv": .tsv
            case "json": .jsonArray
            default: .auto
            }
            let titleHint = url.deletingPathExtension().lastPathComponent
            let input = DropDataInput.bytes(data, format: format, titleHint: titleHint)
            activeInput = input
            runPreview(input: input, useOverrides: false)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func refreshPreview() {
        guard let input = activeInput else { return }
        runPreview(input: input, useOverrides: true)
    }

    private func runPreview(input: DropDataInput, useOverrides: Bool) {
        isBusy = true
        errorMessage = nil
        let themeArg = useOverrides ? selectedTheme : nil
        let primArg = useOverrides ? selectedPrimitive : nil
        let nameArg = useOverrides && !islandNameDraft.trimmingCharacters(in: .whitespaces).isEmpty
            ? islandNameDraft.trimmingCharacters(in: .whitespaces)
            : nil

        Task { @MainActor in
            defer { isBusy = false }
            do {
                let result = try await callbacks.preview(input, themeArg, primArg, nameArg)
                previewPayload = result
                if !useOverrides {
                    islandNameDraft = result.suggestedName
                    selectedTheme = result.suggestedTheme
                    selectedPrimitive = result.suggestedPrimitive
                }
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }

    private static func localizedFieldType(_ raw: String, isEnglish: Bool) -> String {
        switch raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "timestamp", "date", "datetime": return isEnglish ? "Date" : "日期"
        case "enum": return isEnglish ? "Category" : "分类"
        case "text", "string": return isEnglish ? "Text" : "文本"
        case "number", "float", "int", "integer": return isEnglish ? "Number" : "数字"
        case "bool", "boolean": return isEnglish ? "Toggle" : "开关"
        default: return raw
        }
    }

    private func commitIsland() {
        guard let input = activeInput else { return }
        isBusy = true
        errorMessage = nil
        let trimmedName = islandNameDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        let nameArg = trimmedName.isEmpty ? nil : trimmedName
        let themeArg = selectedTheme
        let primArg = selectedPrimitive

        Task { @MainActor in
            defer { isBusy = false }
            do {
                let outcome = try await callbacks.commit(input, themeArg, primArg, nameArg)
                onCreated(outcome)
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }
}
