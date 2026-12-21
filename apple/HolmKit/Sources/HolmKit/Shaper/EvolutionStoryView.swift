import SwiftUI

/// Outcome returned when forking a historical revision into an independent new island.
public struct ForkIslandResultModel: Sendable, Equatable {
    public let newIslandId: String
    public let newIslandName: String
    public let copiedRecordCount: UInt64

    public init(newIslandId: String, newIslandName: String, copiedRecordCount: UInt64) {
        self.newIslandId = newIslandId
        self.newIslandName = newIslandName
        self.copiedRecordCount = copiedRecordCount
    }
}

/// Horizontal growth-rings evolution filmstrip view ("小岛演变胶片").
///
/// Users scrub across chronological revisions, read plain-language diffs (zero raw field names),
/// and can tap "分叉为新岛" to clone any historical frame into an independent new island
/// (defaults to 0 real records; source island is never touched).
public struct EvolutionStoryView: View {
    public let islandId: String
    public let islandName: String
    public let loadFrames: @Sendable (String) async throws -> [EvolutionFrameRecord]
    public let onForkRevision: @Sendable (_ revId: String, _ newName: String, _ copyRecords: Bool) async throws -> ForkIslandResultModel
    public let onDismiss: (() -> Void)?

    @State private var frames: [EvolutionFrameRecord] = []
    @State private var selectedIndex: Int = 0
    @State private var isLoading: Bool = true
    @State private var errorMessage: String?

    @State private var showForkSheet: Bool = false
    @State private var forkNameDraft: String = ""
    @State private var copyExistingRecords: Bool = false
    @State private var isForking: Bool = false

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(
        islandId: String,
        islandName: String,
        loadFrames: @escaping @Sendable (String) async throws -> [EvolutionFrameRecord],
        onForkRevision: @escaping @Sendable (_ revId: String, _ newName: String, _ copyRecords: Bool) async throws -> ForkIslandResultModel,
        onDismiss: (() -> Void)? = nil
    ) {
        self.islandId = islandId
        self.islandName = islandName
        self.loadFrames = loadFrames
        self.onForkRevision = onForkRevision
        self.onDismiss = onDismiss
    }

    private var isEnglish: Bool { HolmKitL10n.isEnglish() }

    private var selectedFrame: EvolutionFrameRecord? {
        guard frames.indices.contains(selectedIndex) else { return nil }
        return frames[selectedIndex]
    }

    public var body: some View {
        NavigationStack {
            Group {
                if isLoading {
                    ProgressView(isEnglish ? "Loading evolution timeline..." : "正在加载演变胶片...")
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if let errorMessage, frames.isEmpty {
                    ContentUnavailableView(
                        isEnglish ? "Couldn't load timeline" : "加载失败",
                        systemImage: "exclamationmark.triangle",
                        description: Text(errorMessage)
                    )
                } else if frames.isEmpty {
                    ContentUnavailableView(
                        isEnglish ? "No history yet" : "暂无演变记录",
                        systemImage: "clock.arrow.circlepath",
                        description: Text(isEnglish ? "Changes to this island will appear here." : "对小岛的每一次调整都会自动留存成一帧。")
                    )
                } else {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 20) {
                            growthRingsSection
                            if let frame = selectedFrame {
                                frameDetailCard(frame)
                            }
                            if let errorMessage {
                                Text(errorMessage)
                                    .font(.caption)
                                    .foregroundStyle(.red)
                            }
                        }
                        .padding(20)
                    }
                }
            }
            .navigationTitle(isEnglish ? "Evolution Story" : "小岛演变胶片")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                if let onDismiss {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(isEnglish ? "Done" : "完成") {
                            onDismiss()
                        }
                    }
                }
            }
            .task {
                await reload()
            }
            .sheet(isPresented: $showForkSheet) {
                if let frame = selectedFrame {
                    forkConfirmationSheet(for: frame)
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 520, idealWidth: 600, minHeight: 440, idealHeight: 520)
        #endif
    }

    private var growthRingsSection: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(isEnglish ? "Growth Rings" : "成长年轮")
                    .font(.headline)
                Spacer()
                Text(
                    isEnglish
                        ? "Frame \(selectedIndex + 1) of \(frames.count)"
                        : "第 \(selectedIndex + 1) / \(frames.count) 帧"
                )
                .font(.caption.monospacedDigit())
                .foregroundStyle(.secondary)
            }

            // Horizontal filmstrip selector.
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 10) {
                    ForEach(Array(frames.enumerated()), id: \.element.id) { idx, frame in
                        let isSelected = idx == selectedIndex
                        Button {
                            HolmReducedMotion.perform(.easeOut(duration: 0.16), reduceMotion: reduceMotion) {
                                selectedIndex = idx
                            }
                        } label: {
                            VStack(spacing: 6) {
                                Circle()
                                    .fill(isSelected ? Color.accentColor : Color.secondary.opacity(0.25))
                                    .frame(width: isSelected ? 14 : 10, height: isSelected ? 14 : 10)
                                Text(badgeLabel(index: idx, frame: frame))
                                    .font(.caption2.weight(isSelected ? .semibold : .regular).monospacedDigit())
                                    .lineLimit(1)
                                    .fixedSize(horizontal: true, vertical: false)
                            }
                            .padding(.horizontal, 10)
                            .padding(.vertical, 8)
                            .background(
                                isSelected ? Color.accentColor.opacity(0.14) : Color.secondary.opacity(0.08),
                                in: RoundedRectangle(cornerRadius: 10)
                            )
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.vertical, 2)
            }

            if frames.count > 1 {
                Slider(
                    value: Binding(
                        get: { Double(selectedIndex) },
                        set: { newValue in
                            let clamped = min(max(Int(newValue.rounded()), 0), frames.count - 1)
                            if clamped != selectedIndex {
                                selectedIndex = clamped
                            }
                        }
                    ),
                    in: 0...Double(frames.count - 1),
                    step: 1
                )
                .accessibilityLabel(isEnglish ? "Select evolution frame" : "选择演变帧")
            }
        }
    }

    private func frameDetailCard(_ frame: EvolutionFrameRecord) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .top) {
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 8) {
                        Text(frame.summary)
                            .font(.title3.weight(.semibold))
                        if frame.isHead {
                            Text(isEnglish ? "Current" : "当前")
                                .font(.caption2.weight(.semibold))
                                .padding(.horizontal, 8)
                                .padding(.vertical, 3)
                                .background(Color.green.opacity(0.16), in: Capsule())
                                .foregroundStyle(.green)
                        }
                    }
                    Text(formatTimestamp(frame.createdAt))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Spacer()
            }

            Divider()

            VStack(alignment: .leading, spacing: 8) {
                Text(isEnglish ? "What changed" : "本帧变化")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)

                if frame.changeLines.isEmpty {
                    Text(isEnglish ? "Initial snapshot saved." : "保存了当前结构快照。")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                } else {
                    ForEach(Array(frame.changeLines.enumerated()), id: \.offset) { _, line in
                        HStack(alignment: .top, spacing: 8) {
                            Image(systemName: "circle.fill")
                                .font(.system(size: 5))
                                .padding(.top, 6)
                                .foregroundStyle(Color.accentColor)
                            Text(line)
                                .font(.subheadline)
                        }
                    }
                }
            }

            HStack {
                Spacer()
                Button {
                    forkNameDraft = isEnglish ? "\(islandName) Copy" : "\(islandName) 副本"
                    copyExistingRecords = false
                    showForkSheet = true
                } label: {
                    Label(isEnglish ? "Branch as new island" : "分叉为新岛", systemImage: "arrow.triangle.branch")
                }
                .buttonStyle(.borderedProminent)
            }
            .padding(.top, 4)
        }
        .padding(16)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16))
        .id(frame.revId)
        .transition(reduceMotion ? .opacity : .opacity.combined(with: .scale(scale: 0.99)))
    }

    private func forkConfirmationSheet(for frame: EvolutionFrameRecord) -> some View {
        NavigationStack {
            Form {
                Section {
                    TextField(
                        isEnglish ? "New island name" : "新小岛名称",
                        text: $forkNameDraft
                    )
                    Toggle(
                        isEnglish ? "Also copy current records" : "同时复制当前记录",
                        isOn: $copyExistingRecords
                    )
                } footer: {
                    Text(
                        isEnglish
                            ? "The original island stays untouched. By default the new island starts clean with 0 records."
                            : "原小岛不会做任何改动；默认创建纯净新岛（不含真实记录）。"
                    )
                }
            }
            .navigationTitle(isEnglish ? "Branch as new island" : "分叉为新岛")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(isEnglish ? "Cancel" : "取消") {
                        showForkSheet = false
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(isEnglish ? "Create" : "创建新岛") {
                        Task {
                            await performFork(frame: frame)
                        }
                    }
                    .disabled(isForking || forkNameDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 380, minHeight: 220)
        #endif
    }

    private func badgeLabel(index: Int, frame: EvolutionFrameRecord) -> String {
        if frame.isHead {
            return isEnglish ? "Now" : "当前"
        }
        if index == 0 {
            return isEnglish ? "Start" : "起点"
        }
        return "#\(index + 1)"
    }

    private func formatTimestamp(_ ms: Int64) -> String {
        let date = Date(timeIntervalSince1970: Double(ms) / 1000.0)
        return date.formatted(date: .abbreviated, time: .shortened)
    }

    private func reload() async {
        isLoading = true
        errorMessage = nil
        do {
            let loaded = try await loadFrames(islandId)
            frames = loaded
            if let headIdx = loaded.firstIndex(where: \.isHead) {
                selectedIndex = headIdx
            } else {
                selectedIndex = max(0, loaded.count - 1)
            }
        } catch {
            errorMessage = error.localizedDescription
        }
        isLoading = false
    }

    private func performFork(frame: EvolutionFrameRecord) async {
        let trimmedName = forkNameDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedName.isEmpty, !isForking else { return }
        isForking = true
        errorMessage = nil
        defer { isForking = false }

        do {
            _ = try await onForkRevision(frame.revId, trimmedName, copyExistingRecords)
            showForkSheet = false
            onDismiss?()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
