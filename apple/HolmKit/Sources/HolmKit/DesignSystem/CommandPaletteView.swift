import SwiftUI

/// Cross-platform `⌘K` Command Palette overlay with fuzzy matching and full keyboard navigation.
/// Uses `TextField.onSubmit` so Chinese IME candidate confirmation never triggers accidental execution.
public struct CommandPaletteView: View {
    public let items: [CommandPaletteItem]
    public let currentIslandId: String?
    public let defaultCreateFormViewId: String
    public let onSelect: (CommandPaletteItem) -> Void
    public let onSelectRouteIntent: ((CommandPaletteRouteIntent) -> Void)?
    public let onQuickCapture: ((String) -> Void)?
    public let onDismiss: () -> Void

    @State private var query: String = ""
    @State private var selectedItemId: String?
    @FocusState private var isSearchFocused: Bool

    public init(
        items: [CommandPaletteItem],
        currentIslandId: String? = nil,
        defaultCreateFormViewId: String = "create",
        onSelect: @escaping (CommandPaletteItem) -> Void,
        onSelectRouteIntent: ((CommandPaletteRouteIntent) -> Void)? = nil,
        onQuickCapture: ((String) -> Void)? = nil,
        onDismiss: @escaping () -> Void
    ) {
        self.items = items
        self.currentIslandId = currentIslandId
        self.defaultCreateFormViewId = defaultCreateFormViewId
        self.onSelect = onSelect
        self.onSelectRouteIntent = onSelectRouteIntent
        self.onQuickCapture = onQuickCapture
        self.onDismiss = onDismiss
    }

    private var isEnglish: Bool {
        HolmKitL10n.isEnglish()
    }

    private var filteredItems: [CommandPaletteItem] {
        CommandPaletteMatcher.filter(items: items, query: query)
    }

    private var routeSuggestions: [CommandPaletteRouteSuggestion] {
        guard onSelectRouteIntent != nil else { return [] }
        return CommandPaletteMatcher.matchRouteIntents(
            query: query,
            currentIslandId: currentIslandId,
            defaultCreateFormViewId: defaultCreateFormViewId,
            hasHighScoreCommandHit: !filteredItems.isEmpty,
            language: isEnglish ? .en : .zhHans
        )
    }

    public var body: some View {
        ZStack {
            Color.black.opacity(0.24)
                .ignoresSafeArea()
                .onTapGesture {
                    dismissPalette()
                }

            paletteCard
                .padding(.horizontal, DesignTokens.Spacing.lg)
                .padding(.top, 56)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        }
        .onAppear {
            query = ""
            selectedItemId = filteredItems.first(where: \.isEnabled)?.id
            isSearchFocused = true
        }
        .onChange(of: query) { _, _ in
            let current = filteredItems
            if let selectedItemId,
               current.contains(where: { $0.id == selectedItemId && $0.isEnabled }) {
                return
            }
            selectedItemId = current.first(where: \.isEnabled)?.id
        }
    }

    private var paletteCard: some View {
        VStack(spacing: 0) {
            HStack(spacing: DesignTokens.Spacing.sm) {
                Image(systemName: "magnifyingglass")
                    .font(.body)
                    .foregroundStyle(.secondary)

                TextField(
                    isEnglish ? "Search islands, commands, or shortcuts..." : "搜索小岛、全局指令或快捷键...",
                    text: $query
                )
                    .textFieldStyle(.plain)
                    .font(.body)
                    .focused($isSearchFocused)
                    .onSubmit {
                        executeSelectedItem()
                    }
                    .onKeyPress(.upArrow) {
                        moveSelection(delta: -1)
                        return .handled
                    }
                    .onKeyPress(.downArrow) {
                        moveSelection(delta: 1)
                        return .handled
                    }
                    .onKeyPress(.escape) {
                        dismissPalette()
                        return .handled
                    }

                if !query.isEmpty {
                    Button {
                        query = ""
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)
                }

                Text("ESC")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 3)
                    .background(DesignTokens.subtleBorder, in: RoundedRectangle(cornerRadius: 4))
            }
            .padding(.horizontal, DesignTokens.Spacing.lg)
            .padding(.vertical, DesignTokens.Spacing.md)

            Divider()

            let results = filteredItems
            let routes = routeSuggestions
            if results.isEmpty && routes.isEmpty {
                VStack(spacing: DesignTokens.Spacing.sm) {
                    Image(systemName: "magnifyingglass")
                        .font(.title2)
                        .foregroundStyle(.secondary)
                    Text(isEnglish ? "No matching islands or commands" : "没有匹配的岛屿或指令")
                        .font(.subheadline.weight(.medium))
                    Text(isEnglish ? "Try \"caffeine\", \"ledger\", \"tm\", or \"demo\"" : "试试输入「咖啡因」、「记账」、「tm」或「demo」")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                    .frame(maxWidth: .infinity, minHeight: 180)
                    .padding(DesignTokens.Spacing.lg)
            } else {
                if !routes.isEmpty, let onSelectRouteIntent {
                    VStack(alignment: .leading, spacing: 2) {
                        ForEach(routes) { route in
                            Button {
                                dismissPalette()
                                onSelectRouteIntent(route.intent)
                            } label: {
                                HStack(spacing: DesignTokens.Spacing.sm) {
                                    Image(systemName: route.systemImage)
                                        .foregroundStyle(Color.accentColor)
                                        .frame(width: 20)
                                    VStack(alignment: .leading, spacing: 1) {
                                        Text(route.title)
                                            .font(.subheadline.weight(.medium))
                                        Text(route.subtitle)
                                            .font(.caption2)
                                            .foregroundStyle(.secondary)
                                    }
                                    Spacer()
                                }
                                .padding(.horizontal, DesignTokens.Spacing.md)
                                .padding(.vertical, 6)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.vertical, DesignTokens.Spacing.xs)
                    if !results.isEmpty {
                        Divider()
                    }
                }
                if let onQuickCapture,
                   !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
                    Button {
                        onQuickCapture(trimmed)
                    } label: {
                        HStack(spacing: DesignTokens.Spacing.sm) {
                            Image(systemName: "bolt.fill")
                                .font(.caption)
                                .foregroundStyle(DesignTokens.toneColor(.positive))
                                .frame(width: 20)
                            Text(isEnglish ? "Quick capture: \"\(trimmed)\"" : "离线速记：「\(trimmed)」")
                                .font(.subheadline.weight(.medium))
                                .lineLimit(1)
                            Spacer()
                            Text(isEnglish ? "0 Key" : "零密钥")
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                        }
                        .padding(.horizontal, DesignTokens.Spacing.md)
                        .padding(.vertical, 8)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    Divider()
                }
                ScrollViewReader { proxy in
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 2) {
                            let showGroupHeaders = query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                            let islandItems = results.filter { $0.group == .islands }
                            let commandItems = results.filter { $0.group == .commands }

                            if showGroupHeaders {
                                if !islandItems.isEmpty {
                                    sectionHeader(isEnglish ? "Switch Island" : "切换小岛")
                                    ForEach(islandItems) { item in
                                        rowView(item)
                                    }
                                }
                                if !commandItems.isEmpty {
                                    sectionHeader(isEnglish ? "Commands" : "全局指令")
                                    ForEach(commandItems) { item in
                                        rowView(item)
                                    }
                                }
                            } else {
                                ForEach(results) { item in
                                    rowView(item)
                                }
                            }
                        }
                        .padding(DesignTokens.Spacing.sm)
                    }
                    .onChange(of: selectedItemId) { _, newId in
                        if let newId {
                            withAnimation(.snappy(duration: 0.12)) {
                                proxy.scrollTo(newId, anchor: .center)
                            }
                        }
                    }
                }
            }
        }
        .frame(maxWidth: 560, maxHeight: 420)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.lg))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.lg)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
        .shadow(color: .black.opacity(0.22), radius: 24, y: 12)
        .onKeyPress(.escape) {
            dismissPalette()
            return .handled
        }
    }

    private func sectionHeader(_ title: String) -> some View {
        Text(title)
            .font(.caption.weight(.semibold))
            .foregroundStyle(.secondary)
            .padding(.horizontal, DesignTokens.Spacing.sm)
            .padding(.top, DesignTokens.Spacing.xs)
            .padding(.bottom, 2)
    }

    private func rowView(_ item: CommandPaletteItem) -> some View {
        let isSelected = item.id == selectedItemId
        return Button {
            guard item.isEnabled else { return }
            selectAndDismiss(item)
        } label: {
            HStack(spacing: DesignTokens.Spacing.md) {
                Image(systemName: item.systemImage)
                    .font(.body)
                    .foregroundStyle(item.isEnabled ? (isSelected ? Color.accentColor : Color.primary) : Color.secondary)
                    .frame(width: 24)

                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(item.title)
                            .font(.subheadline.weight(.medium))
                            .foregroundStyle(item.isEnabled ? .primary : .secondary)

                        if item.isCurrentIsland {
                            Text(isEnglish ? "Current" : "当前")
                                .font(.caption2.weight(.semibold))
                                .padding(.horizontal, 6)
                                .padding(.vertical, 1)
                                .background(Color.accentColor.opacity(0.14), in: Capsule())
                                .foregroundStyle(Color.accentColor)
                        }

                        if item.isPinnedToMenuBar {
                            Image(systemName: "pin.fill")
                                .font(.caption2)
                                .foregroundStyle(.orange)
                        }
                    }

                    Text(item.subtitle)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }

                Spacer(minLength: 8)

                if let hint = item.shortcutHint, !hint.isEmpty {
                    Text(hint)
                        .font(.caption.weight(.medium).monospaced())
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(DesignTokens.subtleBorder, in: RoundedRectangle(cornerRadius: 5))
                }
            }
            .padding(.horizontal, DesignTokens.Spacing.md)
            .padding(.vertical, DesignTokens.Spacing.sm)
            .contentShape(Rectangle())
            .background(
                isSelected
                    ? Color.accentColor.opacity(0.14)
                    : Color.clear,
                in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
            )
        }
        .buttonStyle(.plain)
        .disabled(!item.isEnabled)
        .id(item.id)
    }

    private func moveSelection(delta: Int) {
        let enabled = filteredItems.filter(\.isEnabled)
        guard !enabled.isEmpty else {
            selectedItemId = nil
            return
        }
        guard let currentId = selectedItemId,
              let currentIdx = enabled.firstIndex(where: { $0.id == currentId }) else {
            selectedItemId = delta >= 0 ? enabled.first?.id : enabled.last?.id
            return
        }
        let nextIdx = (currentIdx + delta + enabled.count) % enabled.count
        selectedItemId = enabled[nextIdx].id
    }

    private func executeSelectedItem() {
        let results = filteredItems
        let target = results.first(where: { $0.id == selectedItemId && $0.isEnabled })
            ?? results.first(where: \.isEnabled)
        guard let target else { return }
        selectAndDismiss(target)
    }

    private func selectAndDismiss(_ item: CommandPaletteItem) {
        query = ""
        onDismiss()
        onSelect(item)
    }

    private func dismissPalette() {
        query = ""
        onDismiss()
    }
}
