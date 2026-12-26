import SwiftUI

/// Explicit preference categories for Shaper Memory (mirrors `FfiMemoryCategory`, Design v2 §9.2).
public enum ShaperMemoryCategory: String, CaseIterable, Sendable, Equatable, Identifiable {
    case styleLayout = "style_layout"
    case unitThreshold = "unit_threshold"
    case favoriteInstruction = "favorite_instruction"

    public var id: String { rawValue }

    public func title(language: SuggestionLanguage = .zhHans) -> String {
        switch (self, language) {
        case (.styleLayout, .zhHans): return "审美与布局"
        case (.unitThreshold, .zhHans): return "单位与阈值"
        case (.favoriteInstruction, .zhHans): return "常用指令收藏"
        case (.styleLayout, .en): return "Style & Layout"
        case (.unitThreshold, .en): return "Units & Thresholds"
        case (.favoriteInstruction, .en): return "Favorite Prompts"
        }
    }

    public var systemImage: String {
        switch self {
        case .styleLayout: return "paintbrush"
        case .unitThreshold: return "ruler"
        case .favoriteInstruction: return "bookmark"
        }
    }
}

/// One visible, user-editable Shaper Memory item (mirrors `FfiShaperMemory`, Design v2 §9.2).
public struct ShaperMemoryItem: Identifiable, Sendable, Equatable {
    public let memoryId: String
    public let category: ShaperMemoryCategory
    public let keySlug: String
    public let content: String
    public let enabled: Bool
    public let createdAtMs: Int64
    public let updatedAtMs: Int64

    public var id: String { memoryId }

    public init(
        memoryId: String,
        category: ShaperMemoryCategory,
        keySlug: String,
        content: String,
        enabled: Bool,
        createdAtMs: Int64 = 0,
        updatedAtMs: Int64 = 0
    ) {
        self.memoryId = memoryId
        self.category = category
        self.keySlug = keySlug
        self.content = content
        self.enabled = enabled
        self.createdAtMs = createdAtMs
        self.updatedAtMs = updatedAtMs
    }
}

/// Restrained Apple-style translucent capsule placed on a dedicated row **below** `scopeBadge`
/// in narrow (300–340pt) Shaper inspectors so it never squeezes titles or truncates awkwardly
/// (Design v2 §3.2 B.4 & §8.1–§8.2).
public struct MemoryStatusCapsule: View {
    public let memories: [ShaperMemoryItem]
    public let candidates: [OfflineMemoryCandidate]
    public let injectMemoriesForRequest: Bool
    public let lastInjectedCount: Int
    public let injectedMemoryIds: Set<String>
    public let language: SuggestionLanguage
    public let onToggleInjectForRequest: (Bool) -> Void
    public let onToggleMemoryEnabled: (String, Bool) -> Void
    public let onDeleteMemory: (String) -> Void
    public let onAcceptCandidate: ((OfflineMemoryCandidate) -> Void)?
    public let onDismissCandidate: ((String) -> Void)?
    public let onEditMemory: ((ShaperMemoryItem) -> Void)?
    public let onAddMemory: (() -> Void)?

    @State private var isDrawerPresented = false

    public init(
        memories: [ShaperMemoryItem],
        candidates: [OfflineMemoryCandidate] = [],
        injectMemoriesForRequest: Bool = true,
        lastInjectedCount: Int = 0,
        injectedMemoryIds: Set<String> = [],
        language: SuggestionLanguage = .zhHans,
        onToggleInjectForRequest: @escaping (Bool) -> Void = { _ in },
        onToggleMemoryEnabled: @escaping (String, Bool) -> Void = { _, _ in },
        onDeleteMemory: @escaping (String) -> Void = { _ in },
        onAcceptCandidate: ((OfflineMemoryCandidate) -> Void)? = nil,
        onDismissCandidate: ((String) -> Void)? = nil,
        onEditMemory: ((ShaperMemoryItem) -> Void)? = nil,
        onAddMemory: (() -> Void)? = nil
    ) {
        self.memories = memories
        self.candidates = candidates
        self.injectMemoriesForRequest = injectMemoriesForRequest
        self.lastInjectedCount = lastInjectedCount
        self.injectedMemoryIds = injectedMemoryIds
        self.language = language
        self.onToggleInjectForRequest = onToggleInjectForRequest
        self.onToggleMemoryEnabled = onToggleMemoryEnabled
        self.onDeleteMemory = onDeleteMemory
        self.onAcceptCandidate = onAcceptCandidate
        self.onDismissCandidate = onDismissCandidate
        self.onEditMemory = onEditMemory
        self.onAddMemory = onAddMemory
    }

    public var activeCount: Int {
        memories.filter(\.enabled).count
    }

    /// Deterministic single-line summary used by both the capsule label and tests (Design v2 §2.5.1).
    public nonisolated static func formatSummary(
        activeCount: Int,
        injectedCount: Int,
        injectEnabled: Bool,
        language: SuggestionLanguage = .zhHans
    ) -> String {
        switch language {
        case .zhHans:
            if !injectEnabled {
                return "记忆 · 本次已关闭"
            }
            if injectedCount > 0 {
                return "本次参考了你的 \(injectedCount) 条习惯"
            }
            return "记忆 · \(activeCount) 条生效"
        case .en:
            if !injectEnabled {
                return "Memory · Off for this run"
            }
            if injectedCount > 0 {
                return "Using \(injectedCount) of your habits"
            }
            return "Memory · \(activeCount) active"
        }
    }

    public var body: some View {
        let isHighlightingInjection = injectMemoriesForRequest && lastInjectedCount > 0
        Button {
            isDrawerPresented = true
        } label: {
            HStack(spacing: DesignTokens.Spacing.xs) {
                Circle()
                    .fill(dotColor)
                    .frame(width: 6, height: 6)

                Text(
                    Self.formatSummary(
                        activeCount: activeCount,
                        injectedCount: lastInjectedCount,
                        injectEnabled: injectMemoriesForRequest,
                        language: language
                    )
                )
                .font(.caption.weight(.medium))
                .monospacedDigit()
                .foregroundStyle(injectMemoriesForRequest ? Color.primary : Color.secondary)
                .lineLimit(1)
                .truncationMode(.tail)

                Image(systemName: "chevron.down")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(.secondary)
            }
            .padding(.horizontal, DesignTokens.Spacing.sm)
            .padding(.vertical, 4)
            .background(
                isHighlightingInjection
                    ? Color.accentColor.opacity(0.10)
                    : Color.primary.opacity(0.05),
                in: Capsule()
            )
            .overlay(
                Capsule()
                    .strokeBorder(
                        isHighlightingInjection
                            ? Color.accentColor.opacity(0.24)
                            : DesignTokens.subtleBorder,
                        lineWidth: 1
                    )
            )
        }
        .buttonStyle(.plain)
        .accessibilityLabel(
            Self.formatSummary(
                activeCount: activeCount,
                injectedCount: lastInjectedCount,
                injectEnabled: injectMemoriesForRequest,
                language: language
            )
        )
        #if os(macOS)
        .popover(isPresented: $isDrawerPresented, arrowEdge: .bottom) {
            MemoryManagementDrawer(
                memories: memories,
                candidates: candidates,
                injectMemoriesForRequest: injectMemoriesForRequest,
                injectedMemoryIds: injectedMemoryIds,
                language: language,
                onToggleInjectForRequest: onToggleInjectForRequest,
                onToggleMemoryEnabled: onToggleMemoryEnabled,
                onDeleteMemory: onDeleteMemory,
                onAcceptCandidate: onAcceptCandidate,
                onDismissCandidate: onDismissCandidate,
                onEditMemory: onEditMemory,
                onAddMemory: onAddMemory,
                onClose: { isDrawerPresented = false }
            )
            .frame(width: 340, height: 420)
        }
        #else
        .sheet(isPresented: $isDrawerPresented) {
            MemoryManagementDrawer(
                memories: memories,
                candidates: candidates,
                injectMemoriesForRequest: injectMemoriesForRequest,
                injectedMemoryIds: injectedMemoryIds,
                language: language,
                onToggleInjectForRequest: onToggleInjectForRequest,
                onToggleMemoryEnabled: onToggleMemoryEnabled,
                onDeleteMemory: onDeleteMemory,
                onAcceptCandidate: onAcceptCandidate,
                onDismissCandidate: onDismissCandidate,
                onEditMemory: onEditMemory,
                onAddMemory: onAddMemory,
                onClose: { isDrawerPresented = false }
            )
            .presentationDetents([.medium, .large])
        }
        #endif
    }

    private var dotColor: Color {
        if !injectMemoriesForRequest {
            return .secondary.opacity(0.5)
        }
        return lastInjectedCount > 0 ? .accentColor : .secondary
    }
}

/// Inline management drawer grouped by the 3 explicit Shaper Memory categories.
public struct MemoryManagementDrawer: View {
    public let memories: [ShaperMemoryItem]
    public let candidates: [OfflineMemoryCandidate]
    public let injectMemoriesForRequest: Bool
    public let injectedMemoryIds: Set<String>
    public let language: SuggestionLanguage
    public let onToggleInjectForRequest: (Bool) -> Void
    public let onToggleMemoryEnabled: (String, Bool) -> Void
    public let onDeleteMemory: (String) -> Void
    public let onAcceptCandidate: ((OfflineMemoryCandidate) -> Void)?
    public let onDismissCandidate: ((String) -> Void)?
    public let onEditMemory: ((ShaperMemoryItem) -> Void)?
    public let onAddMemory: (() -> Void)?
    public let onClose: () -> Void

    public init(
        memories: [ShaperMemoryItem],
        candidates: [OfflineMemoryCandidate] = [],
        injectMemoriesForRequest: Bool,
        injectedMemoryIds: Set<String> = [],
        language: SuggestionLanguage = .zhHans,
        onToggleInjectForRequest: @escaping (Bool) -> Void,
        onToggleMemoryEnabled: @escaping (String, Bool) -> Void,
        onDeleteMemory: @escaping (String) -> Void,
        onAcceptCandidate: ((OfflineMemoryCandidate) -> Void)? = nil,
        onDismissCandidate: ((String) -> Void)? = nil,
        onEditMemory: ((ShaperMemoryItem) -> Void)? = nil,
        onAddMemory: (() -> Void)? = nil,
        onClose: @escaping () -> Void = {}
    ) {
        self.memories = memories
        self.candidates = candidates
        self.injectMemoriesForRequest = injectMemoriesForRequest
        self.injectedMemoryIds = injectedMemoryIds
        self.language = language
        self.onToggleInjectForRequest = onToggleInjectForRequest
        self.onToggleMemoryEnabled = onToggleMemoryEnabled
        self.onDeleteMemory = onDeleteMemory
        self.onAcceptCandidate = onAcceptCandidate
        self.onDismissCandidate = onDismissCandidate
        self.onEditMemory = onEditMemory
        self.onAddMemory = onAddMemory
        self.onClose = onClose
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack {
                Text(language == .en ? "Shaper Memory" : "Shaper 偏好记忆")
                    .font(.headline)
                Spacer()
                if let onAddMemory {
                    Button(action: onAddMemory) {
                        Image(systemName: "plus")
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .accessibilityLabel(language == .en ? "Add memory" : "新增偏好")
                }
                Button(action: onClose) {
                    Image(systemName: "xmark")
                        .font(.caption.weight(.semibold))
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .accessibilityLabel(language == .en ? "Close" : "关闭")
            }

            Toggle(
                isOn: Binding(
                    get: { !injectMemoriesForRequest },
                    set: { onToggleInjectForRequest(!$0) }
                )
            ) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(language == .en ? "Skip memory for this run" : "单次关闭本次记忆注入")
                        .font(.subheadline.weight(.medium))
                    Text(
                        language == .en
                            ? "Does not change saved enable/disable states."
                            : "仅影响本次塑形请求，不修改已保存开关状态"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }
            }
            .toggleStyle(.switch)
            .controlSize(.small)
            .padding(DesignTokens.Spacing.sm)
            .background(
                DesignTokens.cardBackground,
                in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
            )
            .overlay(
                RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                    .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
            )

            Divider()

            if memories.isEmpty && candidates.isEmpty {
                VStack(spacing: DesignTokens.Spacing.xs) {
                    Spacer()
                    Image(systemName: "sparkles")
                        .font(.title3)
                        .foregroundStyle(.secondary)
                    Text(language == .en ? "No saved preferences yet" : "暂无已保存偏好")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                    Text(
                        language == .en
                            ? "Tell Holm your habits in plain language or confirm discovered suggestions."
                            : "用一句话记下你的习惯，或点击下方自然沉淀的偏好建议一键记住"
                    )
                    .font(.caption)
                    .foregroundStyle(.tertiary)
                    .multilineTextAlignment(.center)
                    Spacer()
                }
                .frame(maxWidth: .infinity)
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: DesignTokens.Spacing.md) {
                        if !candidates.isEmpty {
                            discoveredSection
                        }
                        ForEach(ShaperMemoryCategory.allCases) { category in
                            let group = memories.filter { $0.category == category }
                            if !group.isEmpty {
                                categorySection(category: category, items: group)
                            }
                        }
                    }
                    .padding(.vertical, DesignTokens.Spacing.xs)
                }
            }
        }
        .padding(DesignTokens.Spacing.md)
    }

    private var discoveredSection: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
            Label(
                language == .en ? "Discovered for you" : "为你发现的偏好",
                systemImage: "sparkles"
            )
            .font(.caption.weight(.semibold))
            .foregroundStyle(Color.accentColor)

            ForEach(candidates) { cand in
                VStack(alignment: .leading, spacing: 6) {
                    Text(cand.localizedContent(isEnglish: language == .en))
                        .font(.caption)
                        .foregroundStyle(.primary)
                        .lineLimit(2)
                    HStack(spacing: 6) {
                        Text(cand.localizedReason(isEnglish: language == .en))
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(Color.primary.opacity(0.06), in: Capsule())
                        Spacer()
                        if let onDismissCandidate {
                            Button(language == .en ? "Ignore" : "忽略") {
                                onDismissCandidate(cand.keySlug)
                            }
                            .font(.caption2)
                            .buttonStyle(.plain)
                            .foregroundStyle(.secondary)
                        }
                        if let onAcceptCandidate {
                            Button(language == .en ? "Remember" : "记住") {
                                onAcceptCandidate(cand)
                            }
                            .font(.caption2.weight(.semibold))
                            .buttonStyle(.borderedProminent)
                            .controlSize(.mini)
                        }
                    }
                }
                .padding(DesignTokens.Spacing.sm)
                .background(
                    Color.accentColor.opacity(0.06),
                    in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                        .strokeBorder(Color.accentColor.opacity(0.22), lineWidth: 1)
                )
            }
        }
    }

    private func categorySection(category: ShaperMemoryCategory, items: [ShaperMemoryItem]) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
            Label(category.title(language: language), systemImage: category.systemImage)
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)

            ForEach(items) { item in
                HStack(alignment: .top, spacing: DesignTokens.Spacing.sm) {
                    Toggle(
                        isOn: Binding(
                            get: { item.enabled },
                            set: { onToggleMemoryEnabled(item.memoryId, $0) }
                        )
                    ) {
                        EmptyView()
                    }
                    .labelsHidden()
                    .toggleStyle(.switch)
                    .controlSize(.mini)

                    VStack(alignment: .leading, spacing: 3) {
                        Text(item.content)
                            .font(.caption)
                            .foregroundStyle(item.enabled ? .primary : .secondary)
                            .lineLimit(3)
                        HStack(spacing: 4) {
                            Text(item.category.title(language: language))
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                                .padding(.horizontal, 6)
                                .padding(.vertical, 1)
                                .background(Color.primary.opacity(0.06), in: Capsule())
                            if injectMemoriesForRequest && item.enabled && injectedMemoryIds.contains(item.memoryId) {
                                Text(language == .en ? "Used this turn" : "本次已参考")
                                    .font(.caption2.weight(.medium))
                                    .foregroundStyle(Color.accentColor)
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 1)
                                    .background(Color.accentColor.opacity(0.12), in: Capsule())
                            }
                        }
                    }

                    Spacer(minLength: DesignTokens.Spacing.xs)

                    if let onEditMemory {
                        Button {
                            onEditMemory(item)
                        } label: {
                            Image(systemName: "pencil")
                                .font(.caption2)
                        }
                        .buttonStyle(.plain)
                        .foregroundStyle(.secondary)
                        .accessibilityLabel(language == .en ? "Edit" : "编辑")
                    }

                    Button(role: .destructive) {
                        onDeleteMemory(item.memoryId)
                    } label: {
                        Image(systemName: "trash")
                            .font(.caption2)
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(.secondary)
                    .accessibilityLabel(language == .en ? "Forget this habit" : "忘掉这条")
                }
                .padding(DesignTokens.Spacing.sm)
                .background(
                    (injectMemoriesForRequest && item.enabled && injectedMemoryIds.contains(item.memoryId))
                        ? Color.accentColor.opacity(0.06)
                        : DesignTokens.cardBackground,
                    in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                        .strokeBorder(
                            (injectMemoriesForRequest && item.enabled && injectedMemoryIds.contains(item.memoryId))
                                ? Color.accentColor.opacity(0.28)
                                : DesignTokens.subtleBorder,
                            lineWidth: 1
                        )
                )
            }
        }
    }
}
