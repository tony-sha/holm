import HolmKit
import SwiftUI
import UniformTypeIdentifiers

/// Three-way conflict resolution choice for bidirectional Markdown / Obsidian sync.
public enum MarkdownSyncConflictChoice: String, CaseIterable, Sendable, Equatable {
    case preferFile
    case preferHolm
    case skip
}

/// Summary report displayed after exporting or syncing a Markdown folder.
public struct MarkdownSyncSummary: Sendable, Equatable {
    public let exportedCount: UInt32
    public let importedCount: UInt32
    public let updatedCount: UInt32
    public let skippedCount: UInt32
    public let conflictPaths: [String]
    public let warnings: [String]

    public init(
        exportedCount: UInt32,
        importedCount: UInt32,
        updatedCount: UInt32,
        skippedCount: UInt32,
        conflictPaths: [String],
        warnings: [String]
    ) {
        self.exportedCount = exportedCount
        self.importedCount = importedCount
        self.updatedCount = updatedCount
        self.skippedCount = skippedCount
        self.conflictPaths = conflictPaths
        self.warnings = warnings
    }
}

/// Decoupled callback closures for Integrator wiring against `HolmEngine`.
public struct MarkdownSyncCallbacks: Sendable {
    public let exportFolder: @Sendable (_ folderPath: String) async throws -> MarkdownSyncSummary
    public let syncFolder: @Sendable (
        _ folderPath: String,
        _ policy: MarkdownSyncConflictChoice
    ) async throws -> MarkdownSyncSummary

    public init(
        exportFolder: @escaping @Sendable (_ folderPath: String) async throws -> MarkdownSyncSummary,
        syncFolder: @escaping @Sendable (
            _ folderPath: String,
            _ policy: MarkdownSyncConflictChoice
        ) async throws -> MarkdownSyncSummary
    ) {
        self.exportFolder = exportFolder
        self.syncFolder = syncFolder
    }
}

/// Restrained Apple-native sheet for bidirectional Markdown / Obsidian folder sync
/// with an explicit 3-way conflict resolution prompt (Keep File / Keep Holm / Skip).
public struct MarkdownSyncSheet: View {
    public let islandName: String
    public let callbacks: MarkdownSyncCallbacks
    public let onSynced: (MarkdownSyncSummary) -> Void
    public let onDismiss: () -> Void

    @State private var selectedFolderPath: String?
    @State private var isFolderImporterPresented = false
    @State private var isBusy = false
    @State private var errorMessage: String?
    @State private var latestSummary: MarkdownSyncSummary?
    @State private var pendingConflictPaths: [String] = []
    @State private var isConflictDialogPresented = false

    public init(
        islandName: String,
        callbacks: MarkdownSyncCallbacks,
        onSynced: @escaping (MarkdownSyncSummary) -> Void,
        onDismiss: @escaping () -> Void
    ) {
        self.islandName = islandName
        self.callbacks = callbacks
        self.onSynced = onSynced
        self.onDismiss = onDismiss
    }

    private var isEnglish: Bool {
        HolmKitL10n.isEnglish()
    }

    public var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: DesignTokens.Spacing.lg) {
                    folderPickerCard

                    if let errorMessage {
                        bannerCard(text: errorMessage, isError: true)
                    }

                    actionButtonsRow

                    if let summary = latestSummary {
                        summaryCard(summary)
                    }
                }
                .padding(DesignTokens.Spacing.lg)
            }
            .background(DesignTokens.surfaceBackground)
            .navigationTitle(isEnglish ? "Markdown Sync" : "Markdown 双向同步")
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(isEnglish ? "Done" : "完成", action: onDismiss)
                }
            }
            .fileImporter(
                isPresented: $isFolderImporterPresented,
                allowedContentTypes: [.folder],
                allowsMultipleSelection: false
            ) { result in
                handleFolderSelection(result)
            }
            .confirmationDialog(
                isEnglish ? "Resolve Sync Conflicts" : "发现同步冲突，请选择处理方式",
                isPresented: $isConflictDialogPresented,
                titleVisibility: .visible
            ) {
                Button(isEnglish ? "Keep File Changes" : "以文件为准") {
                    runSync(policy: .preferFile)
                }
                Button(isEnglish ? "Keep Holm Changes" : "以 Holm 为准") {
                    runSync(policy: .preferHolm)
                }
                Button(isEnglish ? "Skip Conflicts" : "跳过冲突项", role: .cancel) {}
            } message: {
                Text(conflictDialogMessage)
            }
        }
        #if os(macOS)
        .frame(minWidth: 520, minHeight: 400)
        #endif
    }

    private var conflictDialogMessage: String {
        let count = pendingConflictPaths.count
        let sample = pendingConflictPaths.prefix(3).joined(separator: "、")
        if isEnglish {
            return "\(count) note(s) changed on both sides (\(sample)). Choose which version to keep."
        }
        return "共有 \(count) 篇笔记在本地文件与 Holm 内同时被修改（\(sample)）。请选择保留哪一侧的内容。"
    }

    private var folderPickerCard: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            Text(isEnglish ? "Target Vault / Notes Folder" : "目标笔记目录（兼容 Obsidian）")
                .font(.headline)

            Text(
                selectedFolderPath ?? (isEnglish ? "No folder selected yet" : "尚未选择本地文件夹")
            )
            .font(.callout)
            .foregroundStyle(selectedFolderPath == nil ? .secondary : .primary)
            .lineLimit(2)
            .textSelection(.enabled)

            HStack {
                Button {
                    isFolderImporterPresented = true
                } label: {
                    Label(isEnglish ? "Choose Folder" : "选择文件夹", systemImage: "folder")
                }
                .buttonStyle(.bordered)

                Spacer()

                Text(
                    isEnglish
                        ? "Max 512 KiB/note · 2,000 notes"
                        : "单篇上限 512 KiB · 最多 2,000 篇"
                )
                .font(.caption2)
                .foregroundStyle(.secondary)
            }
        }
        .padding(DesignTokens.Spacing.md)
        .background(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md, style: .continuous)
                .fill(DesignTokens.cardBackground)
        )
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md, style: .continuous)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }

    private var actionButtonsRow: some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            Button {
                runExport()
            } label: {
                Label(isEnglish ? "Export Notes" : "导出为笔记", systemImage: "square.and.arrow.up")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.bordered)
            .disabled(selectedFolderPath == nil || isBusy)

            Button {
                // Probe with .skip first so both sides stay untouched until user chooses on conflict.
                runSync(policy: .skip)
            } label: {
                Label(isEnglish ? "Two-Way Sync" : "双向同步", systemImage: "arrow.triangle.2.circlepath")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .disabled(selectedFolderPath == nil || isBusy)
        }
    }

    private func summaryCard(_ summary: MarkdownSyncSummary) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            Text(isEnglish ? "Sync Result" : "同步结果")
                .font(.subheadline.weight(.semibold))

            HStack(spacing: DesignTokens.Spacing.md) {
                statPill(label: isEnglish ? "Exported" : "已导出", value: summary.exportedCount)
                statPill(label: isEnglish ? "Imported" : "已导入", value: summary.importedCount)
                statPill(label: isEnglish ? "Updated" : "已更新", value: summary.updatedCount)
                statPill(label: isEnglish ? "Skipped" : "已跳过", value: summary.skippedCount)
            }

            if !summary.conflictPaths.isEmpty {
                bannerCard(
                    text: isEnglish
                        ? "\(summary.conflictPaths.count) conflict(s) detected. Tap Two-Way Sync or resolve below."
                        : "检测到 \(summary.conflictPaths.count) 个冲突文件，尚未覆盖任何内容。",
                    isError: false
                )
                Button(isEnglish ? "Choose Conflict Resolution" : "处理冲突") {
                    pendingConflictPaths = summary.conflictPaths
                    isConflictDialogPresented = true
                }
                .buttonStyle(.bordered)
            }

            ForEach(summary.warnings, id: \.self) { warning in
                bannerCard(text: warning, isError: false)
            }
        }
        .padding(DesignTokens.Spacing.md)
        .background(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md, style: .continuous)
                .fill(DesignTokens.cardBackground)
        )
    }

    private func statPill(label: String, value: UInt32) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text("\(value)")
                .font(.title3.weight(.semibold).monospacedDigit())
            Text(label)
                .font(.caption2)
                .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func bannerCard(text: String, isError: Bool) -> some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            Image(systemName: isError ? "exclamationmark.triangle.fill" : "info.circle.fill")
                .foregroundStyle(isError ? Color.red : Color.orange)
            Text(text)
                .font(.caption)
            Spacer(minLength: 0)
        }
        .padding(DesignTokens.Spacing.sm)
        .background(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm, style: .continuous)
                .fill((isError ? Color.red : Color.orange).opacity(0.1))
        )
    }

    private func handleFolderSelection(_ result: Result<[URL], Error>) {
        switch result {
        case .success(let urls):
            guard let url = urls.first else { return }
            let accessed = url.startAccessingSecurityScopedResource()
            defer {
                if accessed {
                    url.stopAccessingSecurityScopedResource()
                }
            }
            selectedFolderPath = url.path
            errorMessage = nil
        case .failure(let error):
            // User cancels the panel via the system dialog: stay silent.
            guard !ImportPickerPolicy.isUserCancellation(error) else { return }
            errorMessage = error.localizedDescription
        }
    }

    private func runExport() {
        guard let path = selectedFolderPath else { return }
        isBusy = true
        errorMessage = nil
        Task { @MainActor in
            defer { isBusy = false }
            do {
                let summary = try await callbacks.exportFolder(path)
                latestSummary = summary
                onSynced(summary)
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }

    private func runSync(policy: MarkdownSyncConflictChoice) {
        guard let path = selectedFolderPath else { return }
        isBusy = true
        errorMessage = nil
        Task { @MainActor in
            defer { isBusy = false }
            do {
                let summary = try await callbacks.syncFolder(path, policy)
                latestSummary = summary
                if policy == .skip && !summary.conflictPaths.isEmpty {
                    pendingConflictPaths = summary.conflictPaths
                    isConflictDialogPresented = true
                } else {
                    onSynced(summary)
                }
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }
}
