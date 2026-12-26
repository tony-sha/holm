import HolmKit
import SwiftUI
import UniformTypeIdentifiers

/// Restrained Apple-native sheet for batch importing records via deterministic CSV/TSV/JSON
/// parsing (Channel 1) plus optional, transparent, user-triggered model assistance:
/// - Channel 2A: Smart column mapping (header + first 3 sample rows + schema only)
/// - Channel 2B: Free-text structured extraction (pasted text + schema only)
/// - Channel 2C: Targeted repair for invalid rows only with `AI 已修复（原值 → 新值）` diffs
///
/// Decoupled from `HolmCoreFFI` via `BatchImportCallbacks` for clean Integrator wiring.
public struct BatchRecordImportSheet: View {
    public let islandName: String
    public let entities: [BatchEntitySpecSummary]
    public let selectedModelName: String?
    public let callbacks: BatchImportCallbacks
    public let onSessionChanged: ((BatchImportSessionState) -> Void)?
    public let onImported: (_ insertedCount: UInt64) -> Void
    public let onDismiss: () -> Void

    @State private var session: BatchImportSessionState
    @State private var isFileImporterPresented = false
    @State private var isBusy = false
    @State private var busyLabel: String?
    @State private var pendingAiDisclosure: PendingAiAction?
    @State private var editingCell: EditingCellKey?
    @State private var editingDraftText = ""
    @State private var isMappingConfirmationPresented = false
    @FocusState private var isInlineEditorFocused: Bool

    private struct EditingCellKey: Equatable, Hashable {
        let rowIndex: UInt32
        let fieldName: String
    }

    private enum PendingAiAction: Equatable {
        case smartMapColumns(columnCount: Int, sampleRowCount: Int)
        case extractFreeText
        case repairInvalidRows(invalidCount: Int)
    }

    public init(
        islandName: String,
        entities: [BatchEntitySpecSummary],
        initialEntity: String? = nil,
        selectedModelName: String? = nil,
        initialState: BatchImportSessionState? = nil,
        callbacks: BatchImportCallbacks,
        onSessionChanged: ((BatchImportSessionState) -> Void)? = nil,
        onImported: @escaping (_ insertedCount: UInt64) -> Void,
        onDismiss: @escaping () -> Void
    ) {
        self.islandName = islandName
        self.entities = entities
        self.selectedModelName = selectedModelName
        self.callbacks = callbacks
        self.onSessionChanged = onSessionChanged
        self.onImported = onImported
        self.onDismiss = onDismiss

        let resolvedEntity = initialState?.selectedEntity
            ?? initialEntity
            ?? entities.first?.entityName
            ?? ""
        _session = State(
            initialValue: initialState ?? BatchImportSessionState(selectedEntity: resolvedEntity)
        )
    }

    private var isEnglish: Bool {
        HolmKitL10n.isEnglish()
    }

    private var activeEntitySpec: BatchEntitySpecSummary? {
        entities.first(where: { $0.entityName == session.selectedEntity }) ?? entities.first
    }

    private var hasSelectedModel: Bool {
        guard let name = selectedModelName?.trimmingCharacters(in: .whitespacesAndNewlines) else {
            return false
        }
        return !name.isEmpty
    }

    /// Effective column coverage + rejected-row reasons for the current session
    /// (honors manual "忽略此列" overrides, unlike the raw parse result).
    private var preflight: BatchImportPreflightSummary? {
        guard let result = session.parseResult else { return nil }
        return BatchImportPreflight.summarize(
            result: result,
            columnOverrides: session.columnOverrides,
            selectedRowIndices: session.selectedRowIndices
        )
    }

    public var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                ScrollView {
                    VStack(alignment: .leading, spacing: DesignTokens.Spacing.md) {
                        inputSection

                        if session.needsModelSelectionPrompt {
                            missingModelBanner
                        }

                        if let pending = pendingAiDisclosure, let modelName = selectedModelName {
                            aiDisclosureConfirmBar(pending: pending, modelName: modelName)
                        }

                        if let error = session.errorBanner {
                            feedbackBanner(
                                text: error,
                                tone: .critical,
                                systemImage: "exclamationmark.circle.fill",
                                onDismiss: { session.errorBanner = nil }
                            )
                        } else if let info = session.infoBanner {
                            feedbackBanner(
                                text: info,
                                tone: .positive,
                                systemImage: "checkmark.circle.fill",
                                onDismiss: { session.infoBanner = nil }
                            )
                        }

                        if let result = session.parseResult, let spec = activeEntitySpec {
                            columnMappingSection(result: result, spec: spec)
                            previewSection(result: result, spec: spec)
                        }
                    }
                    .padding(DesignTokens.Spacing.lg)
                }

                Divider()
                footerBar
            }
            .background(DesignTokens.surfaceBackground)
            .navigationTitle(isEnglish ? "\(islandName) · Batch Import" : "\(islandName) · 批量导入记录")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(isEnglish ? "Close" : "关闭", action: onDismiss)
                        .disabled(isBusy)
                }
            }
            .fileImporter(
                isPresented: $isFileImporterPresented,
                allowedContentTypes: [.commaSeparatedText, .tabSeparatedText, .json, .plainText],
                allowsMultipleSelection: false
            ) { result in
                handleFileImport(result)
            }
            .alert(
                isEnglish ? "Unmapped columns: partial import" : "有未映射列，将部分导入",
                isPresented: $isMappingConfirmationPresented,
                presenting: preflight
            ) { summary in
                Button(isEnglish ? "Back to mapping" : "返回调整映射", role: .cancel) {}
                Button(
                    isEnglish ? "Import \(summary.selectedRowCount) valid rows anyway" : "仍导入 \(summary.selectedRowCount) 条",
                    role: .destructive
                ) {
                    Task { await runAtomicCommit() }
                }
            } message: { summary in
                Text(mappingConfirmationMessage(summary))
            }
        }
        #if os(macOS)
        .frame(minWidth: 760, idealWidth: 900, minHeight: 560, idealHeight: 680)
        #endif
        .onChange(of: selectedModelName) { _, newValue in
            if let name = newValue, !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                session.clearModelSelectionPrompt()
            }
        }
        .onChange(of: session) { _, updated in
            onSessionChanged?(updated)
        }
    }

    // MARK: - Input Section

    private var inputSection: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack(spacing: DesignTokens.Spacing.sm) {
                if entities.count > 1 {
                    Picker("目标表", selection: $session.selectedEntity) {
                        ForEach(entities) { entity in
                            Text(entity.title).tag(entity.entityName)
                        }
                    }
                    .pickerStyle(.menu)
                    .fixedSize()
                } else if let spec = activeEntitySpec {
                    Label(spec.title, systemImage: "tablecells")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(.secondary)
                }

                HStack(spacing: DesignTokens.Spacing.xs) {
                    Text(isEnglish ? "Format" : "格式")
                        .font(.caption.weight(.medium))
                        .foregroundStyle(.secondary)
                        .fixedSize()

                    Picker(isEnglish ? "Format" : "格式", selection: $session.format) {
                        ForEach(BatchInputFormat.allCases) { format in
                            Text(format.displayName).tag(format)
                        }
                    }
                    .labelsHidden()
                    .pickerStyle(.segmented)
                    .fixedSize()
                }

                Spacer(minLength: DesignTokens.Spacing.sm)

                Button {
                    isFileImporterPresented = true
                } label: {
                    Label(
                        session.uploadedFileName ?? "选择文件",
                        systemImage: "doc.badge.plus"
                    )
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .disabled(isBusy)
            }

            TextEditor(text: $session.rawInput)
                .font(.system(.caption, design: .monospaced))
                .scrollContentBackground(.hidden)
                .padding(DesignTokens.Spacing.sm)
                .frame(minHeight: 112, maxHeight: 160)
                .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))
                .overlay(
                    RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                        .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
                )
                .overlay(alignment: .topLeading) {
                    if session.rawInput.isEmpty {
                        Text("粘贴 CSV / TSV / JSON 数组，或粘贴自由文本（如：Netflix 68/月、iCloud 21/月）…")
                            .font(.caption)
                            .foregroundStyle(.tertiary)
                            .padding(.horizontal, DesignTokens.Spacing.md)
                            .padding(.vertical, DesignTokens.Spacing.sm + 4)
                            .allowsHitTesting(false)
                    }
                }

            HStack(spacing: DesignTokens.Spacing.sm) {
                Button {
                    Task { await runDeterministicParse() }
                } label: {
                    Label("解析预览", systemImage: "bolt.horizontal")
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .disabled(isBusy || session.rawInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)

                if callbacks.onExtractFreeText != nil {
                    Button {
                        requestFreeTextExtraction()
                    } label: {
                        Label("AI 拆解为表格", systemImage: "sparkles")
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .disabled(isBusy || session.rawInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }

                if isBusy, let busyLabel {
                    ProgressView()
                        .controlSize(.small)
                    Text(busyLabel)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }

                Spacer()

                if !session.rawInput.isEmpty {
                    Text("\(session.rawInput.utf8.count) 字节")
                        .font(.caption2)
                        .foregroundStyle(.tertiary)
                        .monospacedDigit()
                }
            }
        }
        .padding(DesignTokens.Spacing.md)
        .background(DesignTokens.cardBackground.opacity(0.65), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }

    // MARK: - Transparent AI Disclosure & Missing Model Prompt

    private var missingModelBanner: some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            Image(systemName: "slider.horizontal.3")
                .foregroundStyle(DesignTokens.toneColor(.warning))
            Text(
                isEnglish
                    ? "No model selected yet. Your pasted/uploaded draft is preserved; select a model to continue using AI assist."
                    : "尚未选择模型。你刚粘贴/上传的内容已完整保留，选模后可继续使用智能辅助。"
            )
                .font(.caption)
                .foregroundStyle(.primary)
            Spacer()
            if let openModelHub = callbacks.onOpenModelHub {
                Button(isEnglish ? "Select Model in Model Hub" : "前往 Model Hub 选模") {
                    onSessionChanged?(session)
                    openModelHub()
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
            }
        }
        .padding(DesignTokens.Spacing.md)
        .background(
            DesignTokens.toneColor(.warning).opacity(0.08),
            in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
        )
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                .strokeBorder(DesignTokens.toneColor(.warning).opacity(0.24), lineWidth: 1)
        )
    }

    private func aiDisclosureConfirmBar(pending: PendingAiAction, modelName: String) -> some View {
        let message: String = switch pending {
        case let .smartMapColumns(columnCount, sampleRowCount):
            BatchImportSessionState.smartMappingDisclosure(
                columnCount: columnCount,
                sampleRowCount: sampleRowCount,
                modelName: modelName
            )
        case .extractFreeText:
            BatchImportSessionState.freeTextDisclosure(modelName: modelName)
        case let .repairInvalidRows(invalidCount):
            BatchImportSessionState.errorRepairDisclosure(
                invalidCount: invalidCount,
                modelName: modelName
            )
        }

        return HStack(spacing: DesignTokens.Spacing.sm) {
            Image(systemName: "sparkles")
                .foregroundStyle(Color.accentColor)
            Text(message)
                .font(.caption)
                .foregroundStyle(.primary)
                .lineLimit(2)
            Spacer(minLength: DesignTokens.Spacing.sm)
            Button("取消") {
                pendingAiDisclosure = nil
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            Button("确认发送") {
                let action = pending
                pendingAiDisclosure = nil
                Task { await executeAiAction(action) }
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .tint(.accentColor)
        }
        .padding(DesignTokens.Spacing.md)
        .background(
            Color.accentColor.opacity(0.08),
            in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
        )
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                .strokeBorder(Color.accentColor.opacity(0.22), lineWidth: 1)
        )
    }

    // MARK: - Column Mapping Section (Channel 2A)

    private func columnMappingSection(result: BatchParseResult, spec: BatchEntitySpecSummary) -> some View {
        // Effective mapping honors manual "忽略此列" overrides; the raw
        // `result.unmappedColumns` would miss columns explicitly ignored.
        let effectiveUnmapped = BatchImportPreflight.summarize(
            result: result,
            columnOverrides: session.columnOverrides,
            selectedRowIndices: session.selectedRowIndices
        ).unmappedColumns

        return VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack(spacing: DesignTokens.Spacing.sm) {
                Label("列映射（\(result.detectedFormat.displayName)）", systemImage: "arrow.left.arrow.right")
                    .font(.subheadline.weight(.medium))

                if !effectiveUnmapped.isEmpty {
                    Text("\(effectiveUnmapped.count) 列未匹配")
                        .font(.caption2.weight(.medium))
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(DesignTokens.toneColor(.warning).opacity(0.12), in: Capsule())
                        .foregroundStyle(DesignTokens.toneColor(.warning))
                        .monospacedDigit()
                }

                Spacer()

                if !effectiveUnmapped.isEmpty, callbacks.onSmartMapColumns != nil {
                    Button {
                        requestSmartColumnMapping(result: result)
                    } label: {
                        Label(
                            isEnglish ? "Smart Match Columns" : "智能匹配列名",
                            systemImage: "sparkles"
                        )
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .disabled(isBusy)
                }
            }

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: DesignTokens.Spacing.sm) {
                    ForEach(result.sourceColumns, id: \.self) { sourceColumn in
                        let activeTarget = session.columnOverrides[sourceColumn]
                            ?? result.columnMappings[sourceColumn]
                            ?? ""
                        let isUnmapped = activeTarget.isEmpty

                        VStack(alignment: .leading, spacing: 4) {
                            Text(sourceColumn)
                                .font(.caption2.weight(.medium))
                                .foregroundStyle(isUnmapped ? DesignTokens.toneColor(.warning) : .secondary)
                                .lineLimit(1)

                            Picker(
                                sourceColumn,
                                selection: Binding(
                                    get: { activeTarget },
                                    set: { newTarget in
                                        session.columnOverrides[sourceColumn] = newTarget
                                        Task { await runDeterministicParse() }
                                    }
                                )
                            ) {
                                Text("忽略此列").tag("")
                                ForEach(spec.fields) { field in
                                    Text(field.name).tag(field.name)
                                }
                            }
                            .labelsHidden()
                            .pickerStyle(.menu)
                            .controlSize(.small)
                            .frame(minWidth: 112)
                        }
                        .padding(.horizontal, DesignTokens.Spacing.sm)
                        .padding(.vertical, 6)
                        .background(
                            isUnmapped
                                ? DesignTokens.toneColor(.warning).opacity(0.06)
                                : DesignTokens.cardBackground,
                            in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                                .strokeBorder(
                                    isUnmapped
                                        ? DesignTokens.toneColor(.warning).opacity(0.28)
                                        : DesignTokens.subtleBorder,
                                    lineWidth: 1
                                )
                        )
                    }
                }
            }

            if !effectiveUnmapped.isEmpty {
                unmappedColumnsWarningCard(columns: effectiveUnmapped)
            }
        }
        .padding(DesignTokens.Spacing.md)
        .background(DesignTokens.cardBackground.opacity(0.65), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }

    /// D-SCHEMA-MAP-01: name the exact columns that will be ignored so a low
    /// mapping coverage never reads as a full import. The commit alert repeats
    /// the list and requires explicit confirmation.
    private func unmappedColumnsWarningCard(columns: [String]) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Label(
                isEnglish
                    ? "\(columns.count) unmapped column(s) will be skipped"
                    : "\(columns.count) 列未映射，导入时将忽略这些列",
                systemImage: "exclamationmark.triangle.fill"
            )
            .font(.caption.weight(.semibold))
            .foregroundStyle(DesignTokens.toneColor(.warning))

            Text(columns.map { "「\($0)」" }.joined(separator: "、"))
                .font(.caption)
                .foregroundStyle(DesignTokens.toneColor(.warning))
                .fixedSize(horizontal: false, vertical: true)

            Text(
                isEnglish
                    ? "Map them to a model field above, or use Smart Match. Otherwise their values are not written to the island."
                    : "请在上方把这些列映射到模型字段，或使用「智能匹配列名」；否则这些列的内容不会写入小岛。"
            )
            .font(.caption2)
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(DesignTokens.Spacing.sm)
        .background(DesignTokens.toneColor(.warning).opacity(0.08), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                .strokeBorder(DesignTokens.toneColor(.warning).opacity(0.3), lineWidth: 1)
        )
    }

    // MARK: - Preview Table Section (Channel 2C + Inline Double-Click Editing)

    private func previewSection(result: BatchParseResult, spec: BatchEntitySpecSummary) -> some View {
        let invalidCount = result.invalidRows.count

        return VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack(spacing: DesignTokens.Spacing.sm) {
                Label("预览确认（共 \(result.rows.count) 行）", systemImage: "list.bullet.rectangle")
                    .font(.subheadline.weight(.medium))
                    .monospacedDigit()

                Text("双击任意单元格可手改")
                    .font(.caption2)
                    .foregroundStyle(.tertiary)

                Spacer()
            }

            if invalidCount > 0, let summary = preflight {
                rejectedRowsReasonsCard(summary: summary, spec: spec)
            }

            ScrollViewReader { proxy in
                ScrollView(.horizontal) {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        tableHeaderRow(spec: spec)
                        Divider()

                        ForEach(result.rows) { row in
                            tableDataRow(row: row, spec: spec)
                                .id(row.rowIndex)
                            Divider()
                        }
                    }
                    .background(DesignTokens.cardBackground)
                    .clipShape(RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))
                    .overlay(
                        RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                            .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
                    )
                }
                .onChange(of: session.highlightedFailingRowIndex) { _, targetRow in
                    if let targetRow {
                        withAnimation(.easeInOut(duration: 0.25)) {
                            proxy.scrollTo(targetRow, anchor: .center)
                        }
                    }
                }
            }
        }
    }

    /// D-CSV-ENUM-01: enumerate every rejected row with its per-field reasons
    /// (e.g. closed enum mismatch), ordered by the spec's field order. The
    /// footer offers the executable next steps (model repair / keep valid
    /// rows). Validation is never weakened: invalid rows stay uncommittable.
    private func rejectedRowsReasonsCard(summary: BatchImportPreflightSummary, spec: BatchEntitySpecSummary) -> some View {
        let maxListedRows = 50
        let listed = Array(summary.rejectedRows.prefix(maxListedRows))
        let hiddenCount = summary.rejectedRows.count - listed.count
        let fieldOrder = Dictionary(uniqueKeysWithValues: spec.fields.enumerated().map { ($1.name, $0) })

        return VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            Label(
                isEnglish
                    ? "\(summary.rejectedRows.count) row(s) rejected — reasons listed"
                    : "\(summary.rejectedRows.count) 行未通过校验，原因如下",
                systemImage: "xmark.octagon.fill"
            )
            .font(.caption.weight(.semibold))
            .foregroundStyle(DesignTokens.toneColor(.critical))

            VStack(alignment: .leading, spacing: 6) {
                ForEach(listed) { rejected in
                    let orderedErrors = rejected.fieldErrors
                        .sorted { lhs, rhs in
                            let lOrder = fieldOrder[lhs.key] ?? Int.max
                            let rOrder = fieldOrder[rhs.key] ?? Int.max
                            if lOrder != rOrder { return lOrder < rOrder }
                            return lhs.key < rhs.key
                        }

                    VStack(alignment: .leading, spacing: 2) {
                        Text(isEnglish ? "Row \(rejected.rowIndex)" : "第 \(rejected.rowIndex) 行")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(DesignTokens.toneColor(.critical))
                        ForEach(orderedErrors, id: \.key) { entry in
                            Text("· \(entry.key)：\(entry.value)")
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }

                if hiddenCount > 0 {
                    Text(
                        isEnglish
                            ? "…and \(hiddenCount) more rejected row(s); the table below highlights every invalid row."
                            : "…另有 \(hiddenCount) 行未列出；下方预览表已高亮全部异常行。"
                    )
                    .font(.caption2)
                    .foregroundStyle(.tertiary)
                }
            }

            HStack(spacing: DesignTokens.Spacing.sm) {
                if callbacks.onRepairInvalidRows != nil {
                    Button {
                        requestRepairInvalidRows(invalidCount: summary.rejectedRows.count)
                    } label: {
                        Label(
                            isEnglish
                                ? "Repair \(summary.rejectedRows.count) Invalid Rows"
                                : "用模型修复这 \(summary.rejectedRows.count) 条异常行",
                            systemImage: "sparkles"
                        )
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .disabled(isBusy)
                }

                Button(isEnglish ? "Select valid rows only" : "仅选合法行") {
                    session.selectOnlyValidRows()
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .disabled(isBusy)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(DesignTokens.Spacing.sm)
        .background(DesignTokens.toneColor(.critical).opacity(0.06), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                .strokeBorder(DesignTokens.toneColor(.critical).opacity(0.28), lineWidth: 1)
        )
    }

    private func tableHeaderRow(spec: BatchEntitySpecSummary) -> some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            Text("选")
                .frame(width: 28, alignment: .center)
            Text("行")
                .frame(width: 36, alignment: .trailing)
            Text("状态")
                .frame(width: 78, alignment: .leading)
            ForEach(spec.fields) { field in
                HStack(spacing: 2) {
                    Text(field.name)
                        .lineLimit(1)
                    if field.required {
                        Text("*")
                            .foregroundStyle(DesignTokens.toneColor(.critical))
                    }
                }
                .frame(minWidth: 120, maxWidth: 180, alignment: .leading)
            }
        }
        .font(.caption.weight(.semibold))
        .foregroundStyle(.secondary)
        .padding(.horizontal, DesignTokens.Spacing.sm)
        .padding(.vertical, DesignTokens.Spacing.sm)
        .background(DesignTokens.surfaceBackground.opacity(0.6))
    }

    private func tableDataRow(row: BatchImportRowPreview, spec: BatchEntitySpecSummary) -> some View {
        let isSelected = session.selectedRowIndices.contains(row.rowIndex)
        let isFailingTarget = session.highlightedFailingRowIndex == row.rowIndex
        let rowTone: SemanticTone = switch row.status {
        case .ready: .positive
        case .defaulted: .warning
        case .invalid: .critical
        }

        return HStack(alignment: .top, spacing: DesignTokens.Spacing.sm) {
            Button {
                session.toggleSelection(for: row.rowIndex)
            } label: {
                Image(systemName: isSelected ? "checkmark.square.fill" : "square")
                    .foregroundStyle(isSelected ? Color.accentColor : Color.secondary)
            }
            .buttonStyle(.plain)
            .frame(width: 28, alignment: .center)
            .frame(minHeight: 22)

            Text("\(row.rowIndex)")
                .font(.caption)
                .foregroundStyle(.secondary)
                .monospacedDigit()
                .frame(width: 36, alignment: .trailing)

            Text(row.status.badgeLabel)
                .font(.caption2.weight(.medium))
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background(DesignTokens.toneColor(rowTone).opacity(0.12), in: Capsule())
                .foregroundStyle(DesignTokens.toneColor(rowTone))
                .frame(width: 78, alignment: .leading)

            ForEach(spec.fields) { field in
                previewCell(row: row, field: field)
                    .frame(minWidth: 120, maxWidth: 180, alignment: .leading)
            }
        }
        .padding(.horizontal, DesignTokens.Spacing.sm)
        .padding(.vertical, DesignTokens.Spacing.sm)
        .background(
            isFailingTarget
                ? DesignTokens.toneColor(.critical).opacity(0.12)
                : (row.status == .invalid ? DesignTokens.toneColor(.critical).opacity(0.045) : Color.clear)
        )
        .overlay(alignment: .leading) {
            if row.status == .invalid || isFailingTarget {
                Rectangle()
                    .fill(DesignTokens.toneColor(.critical).opacity(isFailingTarget ? 0.9 : 0.55))
                    .frame(width: 3)
            }
        }
    }

    private func previewCell(row: BatchImportRowPreview, field: BatchEntityFieldSummary) -> some View {
        let key = EditingCellKey(rowIndex: row.rowIndex, fieldName: field.name)
        let isEditing = editingCell == key
        let value = row.fields[field.name] ?? ""
        let errorMessage = row.fieldErrors[field.name]
        let isDefaulted = row.defaultedFields.contains(field.name)
        let repairDiff = row.repairDiff(for: field.name)

        return VStack(alignment: .leading, spacing: 2) {
            if isEditing {
                #if os(macOS)
                TextField(field.name, text: $editingDraftText)
                    .textFieldStyle(.roundedBorder)
                    .font(.caption)
                    .focused($isInlineEditorFocused)
                    .onSubmit {
                        commitInlineEdit(row: row, fieldName: field.name)
                    }
                    .onExitCommand {
                        editingCell = nil
                    }
                #else
                TextField(field.name, text: $editingDraftText)
                    .textFieldStyle(.roundedBorder)
                    .font(.caption)
                    .focused($isInlineEditorFocused)
                    .onSubmit {
                        commitInlineEdit(row: row, fieldName: field.name)
                    }
                #endif
            } else {
                Text(value.isEmpty ? "—" : value)
                    .font(.caption)
                    .foregroundStyle(value.isEmpty ? .tertiary : .primary)
                    .monospacedDigit()
                    .lineLimit(2)
                    .frame(maxWidth: .infinity, minHeight: 18, alignment: .leading)
                    .contentShape(Rectangle())
                    .onTapGesture(count: 2) {
                        editingCell = key
                        editingDraftText = value
                        isInlineEditorFocused = true
                    }
            }

            if let errorMessage {
                Text(errorMessage)
                    .font(.caption2)
                    .foregroundStyle(DesignTokens.toneColor(.critical))
                    .lineLimit(2)
            } else if let repairDiff {
                Text(repairDiff.badgeText)
                    .font(.caption2)
                    .padding(.horizontal, 5)
                    .padding(.vertical, 1)
                    .background(Color.accentColor.opacity(0.1), in: Capsule())
                    .foregroundStyle(Color.accentColor)
                    .lineLimit(2)
            } else if isDefaulted {
                Text("默认补齐")
                    .font(.caption2)
                    .foregroundStyle(DesignTokens.toneColor(.warning))
            }
        }
    }

    // MARK: - Footer Bar

    private var footerBar: some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            VStack(alignment: .leading, spacing: 2) {
                Text("已选 \(session.selectedRows.count) 条 · \(session.totalInvalidCount) 条待修正")
                    .font(.caption.weight(.medium))
                    .monospacedDigit()
                if session.selectedInvalidCount > 0 {
                    Text("已勾选行中仍含 \(session.selectedInvalidCount) 条异常行，请修正或取消勾选后导入。")
                        .font(.caption2)
                        .foregroundStyle(DesignTokens.toneColor(.critical))
                }
                if let unmapped = preflight?.unmappedColumns, !unmapped.isEmpty {
                    Text(
                        isEnglish
                            ? "\(unmapped.count) unmapped column(s) skipped on import: \(unmapped.joined(separator: ", "))"
                            : "\(unmapped.count) 列未映射，导入时将忽略：\(unmapped.joined(separator: "、"))"
                    )
                        .font(.caption2)
                        .foregroundStyle(DesignTokens.toneColor(.warning))
                        .lineLimit(2)
                }
            }

            Spacer()

            Button("取消", action: onDismiss)
                .buttonStyle(.bordered)
                .disabled(isBusy)

            Button("确认导入 \(session.selectedRows.count) 条") {
                // D-SCHEMA-MAP-01: a partial mapping needs an explicit,
                // informed confirmation before commit. Invalid-row gating in
                // `canCommit` is untouched, so this never admits bad rows.
                if preflight?.requiresMappingConfirmation == true {
                    isMappingConfirmationPresented = true
                } else {
                    Task { await runAtomicCommit() }
                }
            }
            .buttonStyle(.borderedProminent)
            .disabled(isBusy || !session.canCommit)
        }
        .padding(.horizontal, DesignTokens.Spacing.lg)
        .padding(.vertical, DesignTokens.Spacing.md)
        .background(DesignTokens.cardBackground)
    }

    private func mappingConfirmationMessage(_ summary: BatchImportPreflightSummary) -> String {
        let names = summary.unmappedColumns
            .map { isEnglish ? "\u{201C}\($0)\u{201D}" : "「\($0)」" }
            .joined(separator: isEnglish ? ", " : "、")
        let coverage = Int((summary.mappingCoverage * 100).rounded())
        if isEnglish {
            return "\(summary.unmappedColumns.count) unmapped column(s) will not be written to the island: \(names).\n"
                + "Mapping coverage is about \(coverage)% (\(summary.mappedColumnCount)/\(summary.totalColumns) columns). "
                + "Only mapped fields from the \(summary.selectedRowCount) selected valid row(s) will be imported. "
                + "Confirm this partial import, or go back and map the columns for a full import."
        }
        return "以下 \(summary.unmappedColumns.count) 列未映射，不会写入小岛：\(names)。\n"
            + "当前列映射覆盖率约 \(coverage)%（\(summary.mappedColumnCount)/\(summary.totalColumns) 列），"
            + "本次仅导入已映射字段的数据（共 \(summary.selectedRowCount) 条已勾选合法行）。"
            + "请确认这是预期的部分导入；如需完整导入，请返回调整列映射。"
    }

    private func feedbackBanner(
        text: String,
        tone: SemanticTone,
        systemImage: String,
        onDismiss: @escaping () -> Void
    ) -> some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            Image(systemName: systemImage)
                .foregroundStyle(DesignTokens.toneColor(tone))
            Text(text)
                .font(.caption)
                .foregroundStyle(.primary)
                .lineLimit(3)
            Spacer()
            Button(action: onDismiss) {
                Image(systemName: "xmark")
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
            .buttonStyle(.plain)
        }
        .padding(DesignTokens.Spacing.md)
        .background(
            DesignTokens.toneColor(tone).opacity(0.08),
            in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
        )
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                .strokeBorder(DesignTokens.toneColor(tone).opacity(0.24), lineWidth: 1)
        )
    }

    // MARK: - Actions

    private func handleFileImport(_ result: Result<[URL], Error>) {
        switch result {
        case let .success(urls):
            guard let url = urls.first else { return }
            let accessed = url.startAccessingSecurityScopedResource()
            defer {
                if accessed { url.stopAccessingSecurityScopedResource() }
            }
            do {
                let data = try Data(contentsOf: url)
                if session.loadFileBytes(data, fileName: url.lastPathComponent) {
                    Task { await runDeterministicParse() }
                }
            } catch {
                session.errorBanner = "无法读取文件：\(error.localizedDescription)"
            }
        case let .failure(error):
            guard !ImportPickerPolicy.isUserCancellation(error) else { return }
            session.errorBanner = "文件选择失败：\(error.localizedDescription)"
        }
    }

    private func runDeterministicParse() async {
        guard !session.rawInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            return
        }
        isBusy = true
        busyLabel = "正在解析…"
        defer {
            isBusy = false
            busyLabel = nil
        }

        do {
            let parsed = try await callbacks.onParse(
                session.selectedEntity,
                session.rawInput,
                session.format,
                session.columnOverrides
            )
            session.applyParseResult(parsed)
        } catch {
            session.errorBanner = error.localizedDescription
        }
    }

    private func requestSmartColumnMapping(result: BatchParseResult) {
        guard hasSelectedModel else {
            session.requireModelSelection()
            return
        }
        let sampleRows = session.extractRawSampleRows()
        pendingAiDisclosure = .smartMapColumns(
            columnCount: result.sourceColumns.count,
            sampleRowCount: sampleRows.count
        )
    }

    private func requestFreeTextExtraction() {
        guard hasSelectedModel else {
            session.requireModelSelection()
            return
        }
        pendingAiDisclosure = .extractFreeText
    }

    private func requestRepairInvalidRows(invalidCount: Int) {
        guard hasSelectedModel else {
            session.requireModelSelection()
            return
        }
        pendingAiDisclosure = .repairInvalidRows(invalidCount: invalidCount)
    }

    private func executeAiAction(_ action: PendingAiAction) async {
        guard let spec = activeEntitySpec else { return }
        isBusy = true
        defer {
            isBusy = false
            busyLabel = nil
        }

        do {
            switch action {
            case .smartMapColumns:
                guard let handler = callbacks.onSmartMapColumns,
                      let result = session.parseResult
                else { return }
                busyLabel = "正在匹配列名…"
                let sampleRows = session.extractRawSampleRows()
                let req = session.buildSmartMappingRequest(
                    entitySpec: spec,
                    sourceColumns: result.sourceColumns,
                    sampleRowValues: sampleRows
                )
                let suggestedMappings = try await handler(req)
                for (src, dst) in suggestedMappings {
                    session.columnOverrides[src] = dst
                }
                let reparsed = try await callbacks.onParse(
                    session.selectedEntity,
                    session.rawInput,
                    session.format,
                    session.columnOverrides
                )
                session.applyParseResult(reparsed)
                session.infoBanner = "已智能匹配 \(suggestedMappings.count) 列并确定性应用至全部 \(reparsed.rows.count) 行。"

            case .extractFreeText:
                guard let handler = callbacks.onExtractFreeText else { return }
                busyLabel = "正在拆解为表格…"
                let req = BatchFreeTextExtractRequest(rawText: session.rawInput, entitySpec: spec)
                let extracted = try await handler(req)
                session.applyParseResult(extracted)
                session.infoBanner = "已提取 \(extracted.rows.count) 条待确认记录，请核对后导入。"

            case .repairInvalidRows:
                guard let handler = callbacks.onRepairInvalidRows,
                      let req = session.buildErrorRepairRequest(entitySpec: spec)
                else { return }
                busyLabel = "正在修复异常行…"
                let repaired = try await handler(req)
                session.applyRepairedRows(repaired)
            }
        } catch {
            session.errorBanner = error.localizedDescription
        }
    }

    private func commitInlineEdit(row: BatchImportRowPreview, fieldName: String) {
        let updatedText = editingDraftText
        editingCell = nil

        var editedFields = row.fields
        editedFields[fieldName] = updatedText

        Task {
            do {
                let revalidated = try await callbacks.onRevalidateRow(
                    session.selectedEntity,
                    row.rowIndex,
                    editedFields
                )
                session.applyManualRowRevalidation(revalidated, editedField: fieldName)
            } catch {
                session.errorBanner = error.localizedDescription
            }
        }
    }

    private func runAtomicCommit() async {
        guard session.canCommit else { return }
        let approved = session.selectedRows
        isBusy = true
        busyLabel = "正在原子写入…"
        defer {
            isBusy = false
            busyLabel = nil
        }

        do {
            let count = try await callbacks.onCommitBatch(session.selectedEntity, approved)
            onImported(count)
            onDismiss()
        } catch let commitError as BatchImportCommitError {
            // Preserve 100% of checked rows, inline edits, and AI repair diffs on rollback.
            session.recordCommitFailure(commitError)
        } catch {
            session.recordCommitFailure(BatchImportCommitError(message: error.localizedDescription))
        }
    }
}
