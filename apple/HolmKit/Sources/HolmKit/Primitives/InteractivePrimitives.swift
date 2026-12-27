import SwiftUI
#if os(iOS) && canImport(UIKit)
import UIKit
#endif

public struct HolmActionChipsView: View {
    public let node: FlatResolvedNode
    public let props: ActionChipsProps
    public let context: RenderContext

    @State private var isCustomFormExpanded = false
    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(node: FlatResolvedNode, props: ActionChipsProps, context: RenderContext) {
        self.node = node
        self.props = props
        self.context = context
    }

    private var customFormNode: (node: FlatResolvedNode, props: FormProps)? {
        guard let idx = props.customFormNodeIndex,
              let resolved = context.node(at: idx),
              case let .form(formProps) = resolved.kind
        else {
            return nil
        }
        return (resolved, formProps)
    }

    public var body: some View {
        let childContext = context.entering(node)
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let usesCustomTheme = themeSpec != .default
        let cornerRadius: CGFloat = (usesCustomTheme && themeSpec.style == .swissBrutal) ? theme.radiusSM : 999
        let chipRow = HStack(spacing: DesignTokens.Spacing.sm) {
            ForEach(context.children(of: node), id: \.renderId) { child in
                ArenaNodeView(node: child, context: childContext)
            }
            if customFormNode != nil {
                customToggleChip(
                    theme: theme,
                    usesCustomTheme: usesCustomTheme,
                    cornerRadius: cornerRadius
                )
            }
        }

        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            if props.scrollable {
                ScrollView(.horizontal, showsIndicators: false) {
                    chipRow
                        .padding(.vertical, 2)
                }
            } else {
                chipRow
            }

            if isCustomFormExpanded, let custom = customFormNode {
                HolmFormView(
                    node: custom.node,
                    props: custom.props,
                    context: childContext,
                    isInlineCustomSubform: true,
                    onDidSubmitSuccess: {
                        HolmReducedMotion.perform(.snappy(duration: 0.22), reduceMotion: reduceMotion) {
                            isCustomFormExpanded = false
                        }
                    },
                    onCancel: {
                        HolmReducedMotion.perform(.snappy(duration: 0.20), reduceMotion: reduceMotion) {
                            isCustomFormExpanded = false
                        }
                    }
                )
                .holmSelectionAnchor(node: custom.node, context: childContext)
                .id(custom.node.renderId)
                .transition(reduceMotion ? .opacity : .opacity.combined(with: .move(edge: .top)))
            }
        }
    }

    @ViewBuilder
    private func customToggleChip(
        theme: HolmResolvedTheme,
        usesCustomTheme: Bool,
        cornerRadius: CGFloat
    ) -> some View {
        let label = props.customLabel ?? (HolmKitL10n.isEnglish() ? "+ Custom" : "+ 自定义")
        let shape = RoundedRectangle(cornerRadius: cornerRadius)
        let accent = usesCustomTheme ? theme.accentColor : context.accentColor
        let fill: Color = isCustomFormExpanded
            ? accent.opacity(0.14)
            : (usesCustomTheme ? theme.cardColor.opacity(0.6) : DesignTokens.surfaceBackground.opacity(0.5))
        let strokeColor: Color = isCustomFormExpanded ? accent : accent.opacity(0.55)

        Button {
            guard !context.blocksBusinessInteraction else { return }
            HolmSensoryEngine.shared.play(.tick)
            HolmReducedMotion.perform(.snappy(duration: 0.22), reduceMotion: reduceMotion) {
                isCustomFormExpanded.toggle()
            }
        } label: {
            Text(label)
                .font(.system(.caption, design: theme.bodyFontDesign, weight: .medium))
                .padding(.horizontal, 12)
                .padding(.vertical, 7)
                .background(fill, in: shape)
                .overlay(
                    shape.strokeBorder(
                        strokeColor,
                        style: StrokeStyle(lineWidth: 1.2, dash: [4, 3])
                    )
                )
                .foregroundStyle(accent)
        }
        .buttonStyle(.plain)
        .allowsHitTesting(!context.isSelectionMode)
        .accessibilityLabel(label)
        .accessibilityAddTraits(isCustomFormExpanded ? [.isSelected] : [])
    }
}

public struct HolmChipItemView: View {
    public let props: ChipItemProps
    public let context: RenderContext

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme

    public init(props: ChipItemProps, context: RenderContext) {
        self.props = props
        self.context = context
    }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let usesCustomTheme = themeSpec != .default
        let tone = usesCustomTheme
            ? DesignTokens.toneColor(props.tone, theme: theme)
            : DesignTokens.toneColor(props.tone, accent: context.accentColor)
        let pillFill: Color = {
            if props.selected { return usesCustomTheme ? theme.accentColor : tone }
            return usesCustomTheme ? theme.subtleColor : tone.opacity(0.12)
        }()
        let pillInk: Color = {
            if props.selected { return usesCustomTheme ? theme.accentForegroundColor : Color.white }
            if usesCustomTheme {
                return themeSpec.style == .einkMono ? theme.textPrimaryColor : tone
            }
            return tone
        }()
        let borderColor: Color = usesCustomTheme ? theme.borderColor : .clear
        let borderWidth: CGFloat = usesCustomTheme ? max(0.8, min(theme.borderWidth, 1.5)) : 0
        let cornerRadius: CGFloat = (usesCustomTheme && themeSpec.style == .swissBrutal) ? theme.radiusSM : 999
        let shape = RoundedRectangle(cornerRadius: cornerRadius)

        Button {
            guard !context.blocksBusinessInteraction else { return }
            Task {
                await context.triggerAction(props.action)
            }
        } label: {
            HStack(spacing: 5) {
                if let icon = props.icon {
                    Image(systemName: IconRegistry.symbolName(for: icon))
                        .font(.caption)
                }
                Text(props.label)
                    .font(.system(.caption, design: theme.bodyFontDesign, weight: themeSpec.style == .swissBrutal ? .bold : .medium))
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 7)
            .background(pillFill, in: shape)
            .overlay(shape.strokeBorder(borderColor, lineWidth: borderWidth))
            .foregroundStyle(pillInk)
        }
        .buttonStyle(.plain)
        .allowsHitTesting(!context.isSelectionMode)
    }
}

public struct HolmButtonView: View {
    public let props: ButtonProps
    public let context: RenderContext

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme

    public init(props: ButtonProps, context: RenderContext) {
        self.props = props
        self.context = context
    }

    private var parsedShortcut: ParsedKeyboardShortcut? {
        HolmShortcutParser.parse(props.shortcut)
    }

    private var isShortcutActive: Bool {
        !context.blocksBusinessInteraction && !context.isShortcutSuppressed
            && context.store.focusedInputCount == 0 && !props.disabled
    }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let effectiveAccent = themeSpec != .default ? theme.accentColor : context.accentColor
        let base = Button(role: props.variant == .destructive ? .destructive : nil) {
            guard !context.blocksBusinessInteraction else { return }
            Task {
                await context.triggerAction(props.action)
            }
        } label: {
            HStack(spacing: 6) {
                if let icon = props.icon {
                    Image(systemName: IconRegistry.symbolName(for: icon))
                }
                Text(props.label)
            }
            .frame(maxWidth: props.variant == .primary ? .infinity : nil)
        }
        .disabled(props.disabled)
        .help(parsedShortcut.map { "\(props.label) (\($0.displayBadge))" } ?? props.label)
        .holmKeyboardShortcut(parsedShortcut, isEnabled: isShortcutActive)

        Group {
            switch props.variant {
            case .primary:
                base.buttonStyle(.borderedProminent).tint(effectiveAccent)
            case .secondary:
                base.buttonStyle(.bordered)
            case .destructive:
                base.buttonStyle(.bordered).tint(.red)
            case .ghost:
                base.buttonStyle(.borderless)
            }
        }
        .allowsHitTesting(!context.isSelectionMode)
    }
}

public struct HolmIconButtonView: View {
    public let props: IconButtonProps
    public let context: RenderContext

    @State private var isHovered: Bool = false
    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme

    public init(props: IconButtonProps, context: RenderContext) {
        self.props = props
        self.context = context
    }

    private var parsedShortcut: ParsedKeyboardShortcut? {
        HolmShortcutParser.parse(props.shortcut)
    }

    private var isShortcutActive: Bool {
        !context.blocksBusinessInteraction && !context.isShortcutSuppressed
            && context.store.focusedInputCount == 0 && !props.disabled
    }

    private var isDestructiveIcon: Bool {
        props.tone == .critical || props.icon.lowercased().contains("trash") || props.icon.lowercased().contains("delete")
    }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let effectiveAccent = themeSpec != .default ? theme.accentColor : context.accentColor
        let iconColor: Color = {
            if props.disabled { return .secondary }
            if isHovered {
                return isDestructiveIcon ? .red : effectiveAccent
            }
            if props.tone == .critical {
                return DesignTokens.Brand.inkSecondary
            }
            if props.tone == .neutral {
                return DesignTokens.Brand.inkSecondary
            }
            return DesignTokens.Brand.inkSecondary
        }()
        let hoverFill: Color = {
            guard isHovered && !props.disabled else { return .clear }
            return isDestructiveIcon ? Color.red.opacity(0.12) : DesignTokens.Brand.pineMist
        }()

        Button {
            guard !context.blocksBusinessInteraction else { return }
            Task {
                await context.triggerAction(props.action)
            }
        } label: {
            Image(systemName: IconRegistry.symbolName(for: props.icon))
                .font(.system(size: 13, weight: .medium))
                .foregroundStyle(iconColor)
                .frame(width: 28, height: 28)
                .background(hoverFill, in: RoundedRectangle(cornerRadius: 6))
                .contentShape(RoundedRectangle(cornerRadius: 6))
        }
        .buttonStyle(.plain)
        .disabled(props.disabled)
        .allowsHitTesting(!context.isSelectionMode)
        .accessibilityLabel(props.accessibilityLabel)
        .help(parsedShortcut.map { "\(props.accessibilityLabel) (\($0.displayBadge))" } ?? props.accessibilityLabel)
        .holmKeyboardShortcut(parsedShortcut, isEnabled: isShortcutActive)
        #if os(macOS)
        .onHover { hovering in
            isHovered = hovering
        }
        #endif
    }
}

/// IME-safe search bar: owns `@State localQuery` and `@FocusState isFocused`,
/// dispatches changes via 120ms debounce, and never overwrites text while focused.
public struct HolmSearchBarView: View {
    public let renderId: String
    public let props: SearchBarProps
    public let context: RenderContext

    @State private var localQuery: String
    @FocusState private var isFocused: Bool
    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme

    public init(renderId: String? = nil, props: SearchBarProps, context: RenderContext) {
        self.renderId = renderId ?? "search:\(props.stateKey)"
        self.props = props
        self.context = context
        _localQuery = State(initialValue: props.currentValue)
    }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let usesCustomTheme = themeSpec != .default
        let fieldRadius = usesCustomTheme ? theme.radiusSM : DesignTokens.Radius.sm
        HStack(spacing: DesignTokens.Spacing.sm) {
            Image(systemName: IconRegistry.symbolName(for: "search"))
                .foregroundStyle(usesCustomTheme ? theme.textSecondaryColor : .secondary)

            TextField(props.placeholder, text: $localQuery)
                .font(.system(.body, design: theme.bodyFontDesign))
                .foregroundStyle(usesCustomTheme ? theme.textPrimaryColor : .primary)
                .textFieldStyle(.plain)
                .focused($isFocused)
                .onChange(of: isFocused) { _, focused in
                    context.store.setInputFocused(focused, renderId: renderId)
                }
                .onChange(of: localQuery) { _, newValue in
                    guard !context.blocksBusinessInteraction else { return }
                    context.store.scheduleSearchUpdate(stateKey: props.stateKey, query: newValue, viewId: context.viewId)
                }
                .onChange(of: props.currentValue) { _, externalValue in
                    // Never clobber an active IME composition session while the field is focused.
                    if !isFocused && localQuery != externalValue {
                        localQuery = externalValue
                    }
                }

            if !localQuery.isEmpty {
                Button {
                    guard !context.isSelectionMode else { return }
                    localQuery = ""
                    if !context.isPreviewMode {
                        context.store.scheduleSearchUpdate(stateKey: props.stateKey, query: "", viewId: context.viewId)
                    }
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .foregroundStyle(usesCustomTheme ? theme.textSecondaryColor : .secondary)
                }
                .buttonStyle(.plain)
            }
        }
        .padding(.horizontal, DesignTokens.Spacing.md)
        .padding(.vertical, DesignTokens.Spacing.sm)
        .background(
            usesCustomTheme ? theme.subtleColor : DesignTokens.surfaceBackground,
            in: RoundedRectangle(cornerRadius: fieldRadius)
        )
        .overlay(
            RoundedRectangle(cornerRadius: fieldRadius)
                .strokeBorder(
                    usesCustomTheme ? theme.borderColor : DesignTokens.subtleBorder,
                    lineWidth: usesCustomTheme ? max(0.8, min(theme.borderWidth, 1.5)) : 1
                )
        )
        // Constant modifier chain: only the flag changes, so `localQuery` and IME state survive the toggle.
        .allowsHitTesting(!context.isSelectionMode)
        #if os(iOS)
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in
            if isFocused {
                isFocused = false
            }
        }
        #endif
        .onDisappear {
            context.store.setInputFocused(false, renderId: renderId)
        }
    }
}

public struct HolmFormView: View {
    public let node: FlatResolvedNode
    public let props: FormProps
    public let context: RenderContext
    public let isInlineCustomSubform: Bool
    public let onDidSubmitSuccess: (@MainActor () -> Void)?
    public let onCancel: (@MainActor () -> Void)?

    @State private var smartFormState = SmartFormState()
    @State private var decisionFollowupDays: Int = 14
    /// Item 129 / R4-F01: set once `submitForm` succeeded. While the sheet dismisses (focus loss,
    /// cleared-draft reconciliation) controls must not write blank values back into the draft store.
    @State private var didSubmitSuccessfully = false
    /// Item 99 A8 `InlineComposer` collapsible state.
    @State private var isComposerExpanded: Bool
    /// Item 99 A8 `NaturalDraftCard` input & preview confirmation card state.
    @State private var naturalInputText: String = ""
    @State private var isNaturalPreviewExpanded: Bool = false
    /// Focus handle for `InlineComposer` title/body fields (e.g., when expanded via `PromptStarter`).
    @FocusState private var composerFocusedField: String?

    @Environment(\.holmSmartFormFillHandler) private var smartFormHandler
    @Environment(\.holmFormPrefillCoordinator) private var formPrefillCoordinator
    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(
        node: FlatResolvedNode,
        props: FormProps,
        context: RenderContext,
        isInlineCustomSubform: Bool = false,
        onDidSubmitSuccess: (@MainActor () -> Void)? = nil,
        onCancel: (@MainActor () -> Void)? = nil
    ) {
        self.node = node
        self.props = props
        self.context = context
        self.isInlineCustomSubform = isInlineCustomSubform
        self.onDidSubmitSuccess = onDidSubmitSuccess
        self.onCancel = onCancel
        _isComposerExpanded = State(initialValue: !props.collapsible)
    }

    private var isEn: Bool { HolmKitL10n.isEnglish() }

    private func hasFieldInputs(in children: [FlatResolvedNode]) -> Bool {
        children.contains {
            if case .fieldInput = $0.kind { return true }
            return false
        }
    }

    private var formKey: FormDraftKey {
        FormDraftKey(
            viewId: context.viewId,
            formNodeId: node.irNodeId,
            recordId: props.recordId
        )
    }

    private var firstEditableFieldRenderId: String? {
        for child in context.children(of: node) {
            if case let .fieldInput(fieldProps) = child.kind {
                switch fieldProps.fieldType {
                case .text, .integer, .number:
                    return child.renderId
                default:
                    continue
                }
            }
        }
        return nil
    }

    /// Returns the displayed default value for controls whose UI shows an implicit initial choice
    /// (`enumOptions`, `date`, `datetime`, `toggle`). Returns `nil` for text/numeric fields so
    /// optional empty inputs are never populated with synthetic values.
    public static func defaultControlValue(for props: FieldInputProps, now: Date = Date()) -> HolmValue? {
        switch props.fieldType {
        case let .enumOptions(options):
            guard let first = options.first else { return nil }
            return .text(first.value)
        case .date, .datetime:
            return .timestampMs(Int64(now.timeIntervalSince1970 * 1000))
        case .toggle:
            return .bool(false)
        case .text, .integer, .number:
            return nil
        }
    }

    /// Backfills missing control defaults for untouched Enum/Date/Toggle fields without overwriting
    /// any existing draft value, `initialValues`, or `fieldDefaults`.
    @MainActor
    public static func backfillUntouchedControlDefaults(
        children: [FlatResolvedNode],
        formKey: FormDraftKey,
        draftStore: FormDraftStore,
        now: Date = Date()
    ) {
        for child in children {
            if case let .fieldInput(fieldProps) = child.kind,
               let defaultValue = defaultControlValue(for: fieldProps, now: now) {
                draftStore.setDefaultIfMissing(defaultValue, for: formKey, field: fieldProps.field)
            }
        }
    }

    private func resolvedErrors(for children: [FlatResolvedNode]) -> HolmFormErrorResolver.ResolvedErrors {
        HolmFormErrorResolver.resolve(
            rawErrors: context.store.formDraftStore.fieldErrors[formKey] ?? [:],
            children: children
        )
    }

    /// Item 129 / R4-F01: after a successful submit, guarantee a clean (sealed) draft when the form
    /// leaves the screen so the next open of the same record re-hydrates from the latest
    /// `initialValues`. If the user already typed new content after the submit (key unsealed), the
    /// new draft is left untouched.
    @MainActor
    static func finalizeDraftOnDisappear(
        didSubmitSuccessfully: Bool,
        formKey: FormDraftKey,
        draftStore: FormDraftStore
    ) {
        guard didSubmitSuccessfully else { return }
        let hasUserContent = draftStore.draft(for: formKey).values.contains {
            !FormDraftStore.isEmptyValue($0)
        }
        guard !hasUserContent else { return }
        draftStore.clearDraft(for: formKey)
    }

    public var body: some View {
        let childContext = context.entering(node)
        let children = context.children(of: node)
        let errors = resolvedErrors(for: children)

        Group {
            if isInlineCustomSubform {
                inlineCustomSubformBody(children: children, childContext: childContext, errors: errors)
            } else {
                switch props.presentation {
                case .compact:
                    compactFormBody(children: children, childContext: childContext, errors: errors)
                case .inlineComposer:
                    inlineComposerBody(children: children, childContext: childContext, errors: errors)
                case .naturalDraft:
                    naturalDraftBody(children: children, childContext: childContext, errors: errors)
                }
            }
        }
        .holmDismissKeyboardOnOutsideTap()
        .onAppear {
            didSubmitSuccessfully = false
            hydrateDraft(children: children)
            consumePendingPrefillIfMatching(children: children)
        }
        .onDisappear {
            context.store.setInputFocused(false, renderId: "\(node.renderId)#composer")
            Self.finalizeDraftOnDisappear(
                didSubmitSuccessfully: didSubmitSuccessfully,
                formKey: formKey,
                draftStore: context.store.formDraftStore
            )
        }
        .onChange(of: props.fieldDefaults) { _, newDefaults in
            context.store.formDraftStore.hydrateIfNeeded(
                key: formKey,
                initialValues: props.initialValues,
                fieldDefaults: newDefaults
            )
            Self.backfillUntouchedControlDefaults(
                children: children,
                formKey: formKey,
                draftStore: context.store.formDraftStore
            )
        }
        .onChange(of: formPrefillCoordinator?.pendingRequest) { _, _ in
            consumePendingPrefillIfMatching(children: children)
        }
        .onChange(of: composerFocusedField) { _, field in
            context.store.setInputFocused(field != nil, renderId: "\(node.renderId)#composer")
        }
    }

    // MARK: - 1. QuickActionBar Inline Custom Subform (A7)

    @ViewBuilder
    private func inlineCustomSubformBody(
        children: [FlatResolvedNode],
        childContext: RenderContext,
        errors: HolmFormErrorResolver.ResolvedErrors
    ) -> some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let usesCustomTheme = themeSpec != .default
        let autoFocusId = firstEditableFieldRenderId
        let fieldChildren = children.filter {
            if case .fieldInput = $0.kind { return true }
            return false
        }

        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            ViewThatFits(in: .horizontal) {
                HStack(alignment: .top, spacing: DesignTokens.Spacing.sm) {
                    ForEach(fieldChildren, id: \.renderId) { child in
                        if case let .fieldInput(fieldProps) = child.kind {
                            HolmFieldInputView(
                                nodeId: child.irNodeId,
                                renderId: child.renderId,
                                props: fieldProps,
                                formKey: formKey,
                                context: childContext,
                                autoFocusOnAppear: child.renderId == autoFocusId,
                                smartFormState: nil,
                                resolvedErrorOverride: errors.byField[fieldProps.field]
                            )
                            .frame(minWidth: 110)
                            .id(child.renderId)
                        }
                    }

                    VStack(spacing: 4) {
                        Text(" ")
                            .font(.subheadline.weight(.medium))
                            .accessibilityHidden(true)
                        HStack(spacing: 6) {
                            Button {
                                guard !context.blocksBusinessInteraction else { return }
                                submitCurrentForm(children: children)
                            } label: {
                                Text(props.submitLabel)
                                    .font(.subheadline.weight(.semibold))
                            }
                            .buttonStyle(.borderedProminent)
                            .tint(context.accentColor)
                            .holmFormSubmitShortcut(
                                isEnabled: !context.isShortcutSuppressed && !context.isSelectionMode && !context.isPreviewMode
                            )

                            if let onCancel {
                                Button {
                                    context.store.formDraftStore.clearErrors(for: formKey)
                                    onCancel()
                                } label: {
                                    Image(systemName: "xmark")
                                        .font(.caption.weight(.semibold))
                                        .foregroundStyle(.secondary)
                                        .frame(width: 26, height: 26)
                                }
                                .buttonStyle(.plain)
                                .accessibilityLabel(isEn ? "Close" : "收起")
                                .holmFormCancelShortcut(
                                    isEnabled: !context.isShortcutSuppressed && !context.isSelectionMode && !context.isPreviewMode
                                )
                            }
                        }
                    }
                }

                VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
                    ForEach(fieldChildren, id: \.renderId) { child in
                        if case let .fieldInput(fieldProps) = child.kind {
                            HolmFieldInputView(
                                nodeId: child.irNodeId,
                                renderId: child.renderId,
                                props: fieldProps,
                                formKey: formKey,
                                context: childContext,
                                autoFocusOnAppear: child.renderId == autoFocusId,
                                smartFormState: nil,
                                resolvedErrorOverride: errors.byField[fieldProps.field]
                            )
                            .id(child.renderId)
                        }
                    }
                    HStack {
                        if let onCancel {
                            Button(isEn ? "Cancel" : "取消") {
                                context.store.formDraftStore.clearErrors(for: formKey)
                                onCancel()
                            }
                            .buttonStyle(.bordered)
                            .controlSize(.small)
                        }
                        Spacer()
                        Button(props.submitLabel) {
                            guard !context.blocksBusinessInteraction else { return }
                            submitCurrentForm(children: children)
                        }
                        .buttonStyle(.borderedProminent)
                        .controlSize(.small)
                        .tint(context.accentColor)
                    }
                }
            }

            if let banner = errors.combinedBannerText {
                errorBannerView(banner)
            }
        }
        .padding(DesignTokens.Spacing.md)
        .background(
            usesCustomTheme ? theme.subtleColor : DesignTokens.surfaceBackground.opacity(0.85),
            in: RoundedRectangle(cornerRadius: usesCustomTheme ? theme.radiusSM : DesignTokens.Radius.md)
        )
        .overlay(
            RoundedRectangle(cornerRadius: usesCustomTheme ? theme.radiusSM : DesignTokens.Radius.md)
                .strokeBorder(
                    usesCustomTheme ? theme.borderColor : DesignTokens.subtleBorder,
                    lineWidth: 1
                )
        )
    }

    // MARK: - 2. CompactForm (Default, A7)

    @ViewBuilder
    private func compactFormBody(
        children: [FlatResolvedNode],
        childContext: RenderContext,
        errors: HolmFormErrorResolver.ResolvedErrors
    ) -> some View {
        let autoFocusId = firstEditableFieldRenderId
        let showSmartFillBar = !context.isPreviewMode && !context.isSelectionMode && hasFieldInputs(in: children)
        let canCompleteRemaining = showSmartFillBar && smartFormState.shouldShowCompleteEmpty(
            children: children,
            formKey: formKey,
            draftStore: context.store.formDraftStore
        )

        VStack(alignment: .leading, spacing: DesignTokens.Spacing.md) {
            // Item 101: form AI entry lives ONLY in this top header row.
            if HolmAiModuleHeaderGate.showsInlineButton(context)
                || HolmAiModuleHeaderGate.showsHoverCapsule(context) {
                HolmAiModuleHeaderBar(title: nil, irNodeId: node.irNodeId, context: context)
            }
            if showSmartFillBar {
                SmartFormFillBar(
                    form: props,
                    formKey: formKey,
                    children: children,
                    context: childContext,
                    state: smartFormState
                )
            }

            formFieldsList(
                children: children,
                childContext: childContext,
                autoFocusId: autoFocusId,
                showSmartFillBar: showSmartFillBar,
                errors: errors
            )

            if let attachedImage = smartFormState.attachedImage, !context.isPreviewMode {
                SmartFormAttachmentStrip(
                    image: attachedImage,
                    onRemove: {
                        smartFormState.removeAttachedImage()
                    }
                )
            }

            if context.store.currentIslandId == "decision_journal"
                && props.entity == "decision_entry"
                && !context.isPreviewMode {
                decisionFollowupChipsBar
            }

            if let banner = errors.combinedBannerText {
                errorBannerView(banner)
            }

            // Bottom action bar: left on-demand "✨ 补全剩余空项" (ONLY when partially filled),
            // right primary submit button.
            HStack(spacing: DesignTokens.Spacing.sm) {
                if canCompleteRemaining {
                    Button {
                        Task { @MainActor in
                            await smartFormState.executeSmartFill(
                                form: props,
                                formKey: formKey,
                                children: children,
                                context: childContext,
                                handler: smartFormHandler,
                                onlyEmptyFields: true,
                                reduceMotion: reduceMotion
                            )
                        }
                    } label: {
                        HStack(spacing: 4) {
                            if smartFormState.isFilling {
                                ProgressView()
                                    .controlSize(.mini)
                            } else {
                                Image(systemName: "sparkles")
                                    .font(.caption.weight(.semibold))
                            }
                            Text(isEn ? "Complete remaining" : "补全剩余空项")
                                .font(.caption.weight(.medium))
                        }
                        .padding(.horizontal, 11)
                        .padding(.vertical, 7)
                        .foregroundStyle(CapturePackPalette.softGreenInk(for: colorScheme))
                        .background(CapturePackPalette.softGreenFill(for: colorScheme), in: Capsule())
                        .overlay(
                            Capsule()
                                .strokeBorder(CapturePackPalette.softGreenBorder(for: colorScheme).opacity(0.45), lineWidth: 1)
                        )
                    }
                    .buttonStyle(HolmFlatCapsuleButtonStyle())
                    .disabled(smartFormState.isFilling)
                    .accessibilityLabel(isEn ? "Complete remaining empty fields" : "补全剩余空项")
                    .transition(.opacity)
                }

                Button {
                    guard !context.blocksBusinessInteraction else { return }
                    submitCurrentForm(children: children)
                } label: {
                    Text(props.submitLabel)
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                .tint(context.accentColor)
                .allowsHitTesting(!context.isSelectionMode)
                .holmFormSubmitShortcut(
                    isEnabled: !context.isShortcutSuppressed && !context.isSelectionMode && !context.isPreviewMode
                )
            }
            .padding(.top, DesignTokens.Spacing.xs)
            .holmMotionAnimation(.easeInOut(duration: 0.18), value: canCompleteRemaining)
        }
    }

    // MARK: - 3. InlineComposer (Canvas Writing Card, A8)

    @ViewBuilder
    private func inlineComposerBody(
        children: [FlatResolvedNode],
        childContext: RenderContext,
        errors: HolmFormErrorResolver.ResolvedErrors
    ) -> some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let usesCustomTheme = themeSpec != .default
        let cornerRadius = usesCustomTheme ? theme.radiusMD : DesignTokens.Radius.md
        let paperFill = usesCustomTheme ? theme.cardColor : CapturePackPalette.warmPaperFill(for: colorScheme)
        let paperBorder = usesCustomTheme ? theme.borderColor : CapturePackPalette.warmPaperBorder(for: colorScheme)

        if props.collapsible && !isComposerExpanded {
            Button {
                guard !context.blocksBusinessInteraction else { return }
                HolmSensoryEngine.shared.play(.tick)
                let (titleInfo, bodyInfo) = HolmInlineComposerPolicy.locateTitleAndBody(in: children)
                HolmReducedMotion.perform(.snappy(duration: 0.22), reduceMotion: reduceMotion) {
                    isComposerExpanded = true
                }
                Task { @MainActor in
                    try? await Task.sleep(for: .milliseconds(70))
                    composerFocusedField = titleInfo?.props.field ?? bodyInfo?.props.field
                }
            } label: {
                HStack(spacing: DesignTokens.Spacing.sm) {
                    Image(systemName: "square.and.pencil")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(usesCustomTheme ? theme.accentColor : context.accentColor)
                    Text(props.triggerLabel ?? (isEn ? "+ Write new entry" : "+ 写新内容"))
                        .font(.system(.subheadline, design: theme.bodyFontDesign, weight: .medium))
                        .foregroundStyle(usesCustomTheme ? theme.textPrimaryColor : .primary)
                    Spacer()
                    Image(systemName: "chevron.down")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                }
                .padding(.horizontal, DesignTokens.Spacing.md)
                .padding(.vertical, 12)
                .background(paperFill, in: RoundedRectangle(cornerRadius: cornerRadius))
                .overlay(
                    RoundedRectangle(cornerRadius: cornerRadius)
                        .strokeBorder(paperBorder, lineWidth: 1)
                )
            }
            .buttonStyle(.plain)
            .allowsHitTesting(!context.isSelectionMode)
        } else {
            let (titleInfo, bodyInfo) = HolmInlineComposerPolicy.locateTitleAndBody(in: children)
            let excludedIds = Set([titleInfo?.nodeId, bodyInfo?.nodeId].compactMap { $0 })
            let remainingFields = children.filter { child in
                guard case .fieldInput = child.kind else { return false }
                return !excludedIds.contains(child.irNodeId)
            }
            let metaFields = remainingFields.filter { child in
                if case let .fieldInput(fp) = child.kind { return fp.role == .meta || fp.fieldType != .text }
                return false
            }
            let metaNodeIds = Set(metaFields.map(\.irNodeId))
            let extraFields = remainingFields.filter { !metaNodeIds.contains($0.irNodeId) }
            let draftStore = context.store.formDraftStore
            let bodyText = bodyInfo.flatMap { draftStore.value(for: formKey, field: $0.props.field)?.stringValue } ?? ""
            let aiLabel = props.aiAssistLabel ?? (isEn ? "Suggest title & category" : "帮我起标题与分类")

            VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
                // Borderless large title input
                if let titleInfo {
                    let titleShimmer = smartFormState.isShimmering(titleInfo.props.field)
                    VStack(alignment: .leading, spacing: 3) {
                        TextField(
                            titleInfo.props.placeholder ?? titleInfo.props.label,
                            text: Binding(
                                get: { draftStore.value(for: formKey, field: titleInfo.props.field)?.stringValue ?? "" },
                                set: {
                                    draftStore.setValue(.text($0), for: formKey, field: titleInfo.props.field, nodeId: titleInfo.nodeId)
                                    smartFormState.markFieldManuallyEdited(titleInfo.props.field)
                                }
                            )
                        )
                        .font(.system(.title3, design: theme.bodyFontDesign, weight: .semibold))
                        .textFieldStyle(.plain)
                        .focused($composerFocusedField, equals: titleInfo.props.field)
                        .padding(.horizontal, titleShimmer ? 6 : 0)
                        .padding(.vertical, titleShimmer ? 4 : 0)
                        .background(
                            titleShimmer ? CapturePackPalette.softGreenFill(for: colorScheme) : Color.clear,
                            in: RoundedRectangle(cornerRadius: 6)
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: 6)
                                .strokeBorder(
                                    titleShimmer ? CapturePackPalette.softGreenBorder(for: colorScheme) : Color.clear,
                                    lineWidth: 1.5
                                )
                        )
                        .holmMotionAnimation(.easeOut(duration: 0.35), value: titleShimmer)

                        if let err = errors.byField[titleInfo.props.field] {
                            Text(err)
                                .font(.caption)
                                .foregroundStyle(.red)
                        }
                    }
                }

                // Auto-growing multiline body input (min height 80pt)
                if let bodyInfo {
                    let bodyShimmer = smartFormState.isShimmering(bodyInfo.props.field)
                    let bodyPlaceholder = bodyInfo.props.placeholder ?? bodyInfo.props.label
                    let bodyBinding = Binding<String>(
                        get: { draftStore.value(for: formKey, field: bodyInfo.props.field)?.stringValue ?? "" },
                        set: {
                            draftStore.setValue(.text($0), for: formKey, field: bodyInfo.props.field, nodeId: bodyInfo.nodeId)
                            smartFormState.markFieldManuallyEdited(bodyInfo.props.field)
                        }
                    )
                    VStack(alignment: .leading, spacing: 3) {
                        ZStack(alignment: .topLeading) {
                            if bodyBinding.wrappedValue.isEmpty {
                                Text(bodyPlaceholder)
                                    .font(.system(.body, design: theme.bodyFontDesign))
                                    .foregroundStyle(.tertiary)
                                    .allowsHitTesting(false)
                                    .accessibilityHidden(true)
                            }
                            TextField("", text: bodyBinding, axis: .vertical)
                                .font(.system(.body, design: theme.bodyFontDesign))
                                .textFieldStyle(.plain)
                                .lineLimit(4...12)
                                .frame(minHeight: 80, alignment: .topLeading)
                                .focused($composerFocusedField, equals: bodyInfo.props.field)
                                .accessibilityLabel(bodyPlaceholder)
                        }
                        .padding(bodyShimmer ? 6 : 0)
                        .background(
                            bodyShimmer ? CapturePackPalette.softGreenFill(for: colorScheme) : Color.clear,
                            in: RoundedRectangle(cornerRadius: 6)
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: 6)
                                .strokeBorder(
                                    bodyShimmer ? CapturePackPalette.softGreenBorder(for: colorScheme) : Color.clear,
                                    lineWidth: 1.5
                                )
                        )
                        .holmMotionAnimation(.easeOut(duration: 0.35), value: bodyShimmer)

                        if let err = errors.byField[bodyInfo.props.field] {
                            Text(err)
                                .font(.caption)
                                .foregroundStyle(.red)
                        }
                    }
                }

                // Any extra non-meta fields
                if !extraFields.isEmpty {
                    formFieldsList(
                        children: extraFields,
                        childContext: childContext,
                        autoFocusId: nil,
                        showSmartFillBar: true,
                        errors: errors
                    )
                }

                // Thin divider + single-row bottom metadata bar
                if !metaFields.isEmpty {
                    Divider().opacity(0.6)

                    ViewThatFits(in: .horizontal) {
                        HStack(alignment: .center, spacing: DesignTokens.Spacing.md) {
                            ForEach(Array(metaFields.enumerated()), id: \.element.renderId) { idx, child in
                                if idx > 0 {
                                    Spacer(minLength: DesignTokens.Spacing.sm)
                                }
                                if case let .fieldInput(fp) = child.kind {
                                    HolmFieldInputView(
                                        nodeId: child.irNodeId,
                                        renderId: child.renderId,
                                        props: fp,
                                        formKey: formKey,
                                        context: childContext,
                                        autoFocusOnAppear: false,
                                        smartFormState: smartFormState,
                                        compactMetaChrome: true,
                                        resolvedErrorOverride: errors.byField[fp.field]
                                    )
                                    .id(child.renderId)
                                }
                            }
                        }

                        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
                            ForEach(metaFields, id: \.renderId) { child in
                                if case let .fieldInput(fp) = child.kind {
                                    HolmFieldInputView(
                                        nodeId: child.irNodeId,
                                        renderId: child.renderId,
                                        props: fp,
                                        formKey: formKey,
                                        context: childContext,
                                        autoFocusOnAppear: false,
                                        smartFormState: smartFormState,
                                        compactMetaChrome: true,
                                        resolvedErrorOverride: errors.byField[fp.field]
                                    )
                                    .id(child.renderId)
                                }
                            }
                        }
                    }
                }

                if let notice = smartFormState.inlineNotice, !notice.isEmpty {
                    Text(notice)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }

                if let banner = errors.combinedBannerText {
                    errorBannerView(banner)
                }

                // Bottom action bar: left AI assist button, right Cancel + Primary submit
                HStack(spacing: DesignTokens.Spacing.sm) {
                    if !context.isPreviewMode && !context.isSelectionMode {
                        Button {
                            let trimmedBody = bodyText.trimmingCharacters(in: .whitespacesAndNewlines)
                            guard !trimmedBody.isEmpty else {
                                smartFormState.inlineNotice = isEn
                                    ? "Write a few lines first so I can suggest a title and category."
                                    : "先写几句正文，再点我帮你起标题与分类。"
                                return
                            }
                            Task { @MainActor in
                                await smartFormState.executeSmartFill(
                                    form: props,
                                    formKey: formKey,
                                    children: children,
                                    context: childContext,
                                    handler: smartFormHandler,
                                    promptOverride: trimmedBody,
                                    onlyEmptyFields: true,
                                    reduceMotion: reduceMotion
                                )
                            }
                        } label: {
                            HStack(spacing: 4) {
                                if smartFormState.isFilling {
                                    ProgressView().controlSize(.mini)
                                } else {
                                    Image(systemName: "sparkles")
                                        .font(.caption.weight(.semibold))
                                }
                                Text(aiLabel)
                                    .font(.caption.weight(.medium))
                                    .lineLimit(1)
                            }
                            .padding(.horizontal, 10)
                            .padding(.vertical, 6)
                            .foregroundStyle(CapturePackPalette.softGreenInk(for: colorScheme))
                            .background(CapturePackPalette.softGreenFill(for: colorScheme), in: Capsule())
                        }
                        .buttonStyle(.plain)
                        .disabled(smartFormState.isFilling)
                        .accessibilityLabel(aiLabel)
                    }

                    Spacer(minLength: 4)

                    if props.collapsible {
                        Button(isEn ? "Cancel" : "取消") {
                            composerFocusedField = nil
                            context.store.formDraftStore.clearErrors(for: formKey)
                            smartFormState.inlineNotice = nil
                            HolmReducedMotion.perform(.snappy(duration: 0.20), reduceMotion: reduceMotion) {
                                isComposerExpanded = false
                            }
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                        .holmFormCancelShortcut(
                            isEnabled: !context.isShortcutSuppressed && !context.isSelectionMode && !context.isPreviewMode
                        )
                    }

                    Button {
                        guard !context.blocksBusinessInteraction else { return }
                        submitCurrentForm(children: children)
                    } label: {
                        Text(props.submitLabel)
                            .font(.subheadline.weight(.semibold))
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                    .tint(usesCustomTheme ? theme.accentColor : context.accentColor)
                    .allowsHitTesting(!context.isSelectionMode)
                    .holmFormSubmitShortcut(
                        isEnabled: !context.isShortcutSuppressed && !context.isSelectionMode && !context.isPreviewMode
                    )
                }
                .padding(.top, 2)
            }
            .padding(DesignTokens.Spacing.md)
            .background(paperFill, in: RoundedRectangle(cornerRadius: cornerRadius))
            .overlay(
                RoundedRectangle(cornerRadius: cornerRadius)
                    .strokeBorder(paperBorder, lineWidth: 1)
            )
            .transition(reduceMotion ? .opacity : .opacity.combined(with: .scale(scale: 0.99, anchor: .top)))
        }
    }

    // MARK: - 4. NaturalDraftCard (One-Line Natural Input -> Editable Warm Preview Card, A8)

    @ViewBuilder
    private func naturalDraftBody(
        children: [FlatResolvedNode],
        childContext: RenderContext,
        errors: HolmFormErrorResolver.ResolvedErrors
    ) -> some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let usesCustomTheme = themeSpec != .default
        let cornerRadius = usesCustomTheme ? theme.radiusSM : DesignTokens.Radius.sm
        let canParse = !smartFormState.isFilling && !naturalInputText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty

        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            // Single-line natural language input bar
            HStack(spacing: 6) {
                Image(systemName: "sparkles")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(CapturePackPalette.softGreenInk(for: colorScheme))
                    .padding(.leading, 2)

                TextField(
                    props.aiAssistLabel ?? HolmNaturalDraftCopy.defaultPlaceholder(isEnglish: isEn),
                    text: $naturalInputText
                )
                .textFieldStyle(.plain)
                .font(.subheadline)
                .submitLabel(.go)
                .onSubmit {
                    guard canParse, !context.blocksBusinessInteraction else { return }
                    Task { @MainActor in
                        await parseNaturalDraft(prompt: naturalInputText, children: children, childContext: childContext)
                    }
                }

                Button {
                    guard canParse, !context.blocksBusinessInteraction else { return }
                    Task { @MainActor in
                        await parseNaturalDraft(prompt: naturalInputText, children: children, childContext: childContext)
                    }
                } label: {
                    if smartFormState.isFilling {
                        ProgressView()
                            .controlSize(.small)
                            .frame(width: 56, height: 22)
                    } else {
                        Text(isEn ? "Preview" : "解析预览")
                            .font(.caption.weight(.semibold))
                            .padding(.horizontal, 10)
                            .padding(.vertical, 5)
                    }
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
                .tint(usesCustomTheme ? theme.accentColor : context.accentColor)
                .disabled(!canParse)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .background(
                usesCustomTheme ? theme.subtleColor : CapturePackPalette.softGreenFill(for: colorScheme),
                in: RoundedRectangle(cornerRadius: cornerRadius)
            )
            .overlay(
                RoundedRectangle(cornerRadius: cornerRadius)
                    .strokeBorder(
                        usesCustomTheme ? theme.borderColor : CapturePackPalette.softGreenBorder(for: colorScheme).opacity(0.5),
                        lineWidth: 1
                    )
            )
            .allowsHitTesting(!context.isSelectionMode)

            // Clickable sample prompt chips
            if !props.samplePrompts.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        ForEach(props.samplePrompts, id: \.self) { sample in
                            Button {
                                guard !context.blocksBusinessInteraction else { return }
                                naturalInputText = sample
                                HolmSensoryEngine.shared.play(.tick)
                                Task { @MainActor in
                                    await parseNaturalDraft(prompt: sample, children: children, childContext: childContext)
                                }
                            } label: {
                                Text(sample)
                                    .font(.caption)
                                    .foregroundStyle(usesCustomTheme ? theme.textSecondaryColor : .secondary)
                                    .padding(.horizontal, 10)
                                    .padding(.vertical, 4)
                                    .background(
                                        usesCustomTheme ? theme.cardColor : DesignTokens.surfaceBackground.opacity(0.85),
                                        in: Capsule()
                                    )
                                    .overlay(
                                        Capsule()
                                            .strokeBorder(usesCustomTheme ? theme.borderColor : DesignTokens.subtleBorder, lineWidth: 1)
                                    )
                            }
                            .buttonStyle(.plain)
                            .disabled(smartFormState.isFilling)
                            .allowsHitTesting(!context.isSelectionMode)
                        }
                    }
                    .padding(.vertical, 1)
                }
            }

            // Warm 2pt-bordered editable preview confirmation card (zero DB write until confirmed)
            if isNaturalPreviewExpanded {
                VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
                    HStack(spacing: 6) {
                        Image(systemName: "checkmark.seal")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(CapturePackPalette.naturalDraftBorder(for: colorScheme))
                        Text(isEn ? "Review & Confirm" : "解析预览 · 可直接微调")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(usesCustomTheme ? theme.textPrimaryColor : .primary)
                        Spacer()
                        if let summary = smartFormState.lastFillSummary {
                            let badgeText: String = {
                                if summary.isOfflineFallback {
                                    return isEn ? "Local parse" : "离线解析"
                                }
                                if summary.estimatedCount > 0 {
                                    return isEn ? "AI · \(summary.estimatedCount) est." : "AI 解析 · \(summary.estimatedCount) 项估算"
                                }
                                return isEn ? "AI parsed" : "AI 解析"
                            }()
                            Text(badgeText)
                                .font(.caption2.weight(.medium))
                                .padding(.horizontal, 8)
                                .padding(.vertical, 2)
                                .background(CapturePackPalette.softGreenFill(for: colorScheme), in: Capsule())
                                .foregroundStyle(CapturePackPalette.softGreenInk(for: colorScheme))
                        }
                    }

                    if let notice = smartFormState.inlineNotice, !notice.isEmpty {
                        Text(notice)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }

                    formFieldsList(
                        children: children,
                        childContext: childContext,
                        autoFocusId: nil,
                        showSmartFillBar: true,
                        errors: errors
                    )

                    if let banner = errors.combinedBannerText {
                        errorBannerView(banner)
                    }

                    HStack(spacing: DesignTokens.Spacing.sm) {
                        Button(isEn ? "Discard" : "放弃") {
                            discardNaturalDraft()
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                        .holmFormCancelShortcut(
                            isEnabled: !context.isShortcutSuppressed && !context.isSelectionMode && !context.isPreviewMode
                        )

                        Spacer()

                        Button {
                            guard !context.blocksBusinessInteraction else { return }
                            submitCurrentForm(children: children)
                        } label: {
                            Text(props.submitLabel)
                                .font(.subheadline.weight(.semibold))
                        }
                        .buttonStyle(.borderedProminent)
                        .controlSize(.small)
                        .tint(usesCustomTheme ? theme.accentColor : context.accentColor)
                        .allowsHitTesting(!context.isSelectionMode)
                        .holmFormSubmitShortcut(
                            isEnabled: !context.isShortcutSuppressed && !context.isSelectionMode && !context.isPreviewMode
                        )
                    }
                    .padding(.top, 2)
                }
                .padding(DesignTokens.Spacing.md)
                .background(
                    CapturePackPalette.naturalDraftFill(for: colorScheme),
                    in: RoundedRectangle(cornerRadius: usesCustomTheme ? theme.radiusMD : DesignTokens.Radius.md)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: usesCustomTheme ? theme.radiusMD : DesignTokens.Radius.md)
                        .strokeBorder(CapturePackPalette.naturalDraftBorder(for: colorScheme), lineWidth: 2)
                )
                .transition(reduceMotion ? .opacity : .opacity.combined(with: .move(edge: .top)))
            }
        }
    }

    // MARK: - Shared Form Field List & Error Banner

    @ViewBuilder
    private func formFieldsList(
        children: [FlatResolvedNode],
        childContext: RenderContext,
        autoFocusId: String?,
        showSmartFillBar: Bool,
        errors: HolmFormErrorResolver.ResolvedErrors
    ) -> some View {
        ForEach(children, id: \.renderId) { child in
            if case let .fieldInput(fieldProps) = child.kind {
                HolmFieldInputView(
                    nodeId: child.irNodeId,
                    renderId: child.renderId,
                    props: fieldProps,
                    formKey: formKey,
                    context: childContext,
                    autoFocusOnAppear: child.renderId == autoFocusId,
                    smartFormState: showSmartFillBar ? smartFormState : nil,
                    resolvedErrorOverride: errors.byField[fieldProps.field]
                )
                .holmSelectionAnchor(node: child, context: childContext)
                .id(child.renderId)
            } else if case let .tactileDial(dialProps, onChange) = child.kind {
                let existingDraft: Double? = {
                    guard let field = dialProps.field,
                          let val = context.store.formDraftStore.value(for: formKey, field: field) else {
                        return nil
                    }
                    switch val {
                    case let .float(d): return d
                    case let .int(i): return Double(i)
                    default: return nil
                    }
                }()
                HolmTactileDialView(
                    props: dialProps,
                    accentColor: childContext.accentColor,
                    isPreviewMode: childContext.isPreviewMode,
                    externalValue: existingDraft,
                    onChange: { newValue in
                        if let field = dialProps.field {
                            context.store.formDraftStore.setValue(
                                .float(newValue),
                                for: formKey,
                                field: field,
                                nodeId: child.irNodeId
                            )
                            smartFormState.markFieldManuallyEdited(field)
                        }
                        if let stateKey = dialProps.stateKey {
                            Task {
                                await context.store.updateState(
                                    key: stateKey,
                                    value: .float(newValue),
                                    viewId: childContext.viewId
                                )
                            }
                        }
                        if let binding = onChange, !childContext.isPreviewMode {
                            var args = binding.args
                            args["value"] = .float(newValue)
                            Task {
                                await context.store.triggerAction(
                                    ActionInvocation(actionId: binding.actionId, args: args, confirm: binding.confirm),
                                    overrideViewId: childContext.viewId
                                )
                            }
                        }
                    }
                )
                .holmSelectionAnchor(node: child, context: childContext)
                .id(child.renderId)
            } else {
                ArenaNodeView(node: child, context: childContext)
            }
        }
    }

    @ViewBuilder
    private func errorBannerView(_ text: String) -> some View {
        HStack(alignment: .top, spacing: DesignTokens.Spacing.sm) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(.red)
            Text(text)
                .font(.caption)
                .foregroundStyle(.red)
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
        }
        .padding(DesignTokens.Spacing.sm)
        .background(Color.red.opacity(0.08), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                .strokeBorder(Color.red.opacity(0.35), lineWidth: 1)
        )
    }

    // MARK: - Helpers

    @MainActor
    private func hydrateDraft(children: [FlatResolvedNode]) {
        context.store.formDraftStore.hydrateIfNeeded(
            key: formKey,
            initialValues: props.initialValues,
            fieldDefaults: props.fieldDefaults
        )
        Self.backfillUntouchedControlDefaults(
            children: children,
            formKey: formKey,
            draftStore: context.store.formDraftStore
        )
        smartFormState.seedInitialValues(props.initialValues)
    }

    @MainActor
    private func consumePendingPrefillIfMatching(children: [FlatResolvedNode]) {
        guard let request = formPrefillCoordinator?.pendingRequest,
              request.targetFormId == node.irNodeId
        else {
            return
        }
        hydrateDraft(children: children)
        let focusField = HolmFormPrefillPolicy.applyPrefill(
            prefillValues: request.prefillValues,
            children: children,
            formKey: formKey,
            draftStore: context.store.formDraftStore,
            smartFormState: smartFormState,
            systemFields: Set(props.systemFields)
        )
        if props.presentation == .inlineComposer {
            HolmReducedMotion.perform(.snappy(duration: 0.22), reduceMotion: reduceMotion) {
                isComposerExpanded = true
            }
            if let focusField {
                Task { @MainActor in
                    try? await Task.sleep(for: .milliseconds(70))
                    composerFocusedField = focusField
                }
            }
        }
        formPrefillCoordinator?.consume(nonce: request.nonce)
    }

    @MainActor
    private func parseNaturalDraft(
        prompt: String,
        children: [FlatResolvedNode],
        childContext: RenderContext
    ) async {
        let trimmed = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }

        // Reset prior preview draft so a fresh sample chip or prompt cleanly replaces earlier values.
        context.store.formDraftStore.clearDraft(for: formKey)
        smartFormState.resetAfterSubmit()
        hydrateDraft(children: children)

        _ = await smartFormState.executeSmartFill(
            form: props,
            formKey: formKey,
            children: children,
            context: childContext,
            handler: smartFormHandler,
            promptOverride: trimmed,
            onlyEmptyFields: false,
            ignoreExistingProtectedFields: true,
            reduceMotion: reduceMotion
        )
        HolmReducedMotion.perform(.snappy(duration: 0.22), reduceMotion: reduceMotion) {
            isNaturalPreviewExpanded = true
        }
    }

    @MainActor
    private func discardNaturalDraft() {
        context.store.formDraftStore.clearDraft(for: formKey)
        smartFormState.resetAfterSubmit()
        HolmReducedMotion.perform(.snappy(duration: 0.20), reduceMotion: reduceMotion) {
            isNaturalPreviewExpanded = false
        }
    }

    @MainActor
    private func submitCurrentForm(children: [FlatResolvedNode]) {
        Self.backfillUntouchedControlDefaults(
            children: children,
            formKey: formKey,
            draftStore: context.store.formDraftStore
        )
        Task { @MainActor in
            await handleSubmit(children: children)
        }
    }

    private var decisionFollowupChipsBar: some View {
        let isEnglish = HolmKitL10n.isEnglish()
        let options: [(days: Int, label: String)] = [
            (0, isEnglish ? "No reminder" : "不提醒"),
            (7, isEnglish ? "1 week" : "1 周后"),
            (14, isEnglish ? "2 weeks" : "2 周后"),
            (30, isEnglish ? "1 month" : "1 个月后"),
        ]
        return VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 5) {
                Image(systemName: "repeat.circle")
                    .font(.caption)
                    .foregroundStyle(context.accentColor)
                Text(isEnglish ? "Follow-up Check-in" : "约定回访")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                Spacer()
                if decisionFollowupDays > 0 {
                    Text(
                        isEnglish
                            ? "Gentle ping in Routines"
                            : "到期在「自动任务」轻声问你"
                    )
                    .font(.caption2)
                    .foregroundStyle(.tertiary)
                }
            }

            HStack(spacing: 6) {
                ForEach(options, id: \.days) { opt in
                    let selected = decisionFollowupDays == opt.days
                    Button {
                        decisionFollowupDays = opt.days
                        HolmSensoryEngine.shared.play(.tick)
                    } label: {
                        Text(opt.label)
                            .font(.caption.weight(selected ? .semibold : .regular))
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 6)
                            .background(
                                selected ? context.accentColor : DesignTokens.surfaceBackground,
                                in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                            )
                            .overlay(
                                RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                                    .strokeBorder(selected ? context.accentColor : DesignTokens.subtleBorder, lineWidth: 1)
                            )
                            .foregroundStyle(selected ? Color.white : Color.primary)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(isEnglish ? "Follow-up: \(opt.label)" : "约定回访：\(opt.label)")
                    .accessibilityAddTraits(selected ? [.isSelected] : [])
                }
            }
        }
        .padding(DesignTokens.Spacing.sm)
        .background(DesignTokens.surfaceBackground.opacity(0.6), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }

    @MainActor
    private func handleSubmit(children: [FlatResolvedNode]) async {
        let draftStore = context.store.formDraftStore

        // InlineComposer: auto-derive 14-char title from body if title is empty, block if both empty.
        if props.presentation == .inlineComposer {
            let composerErrors = HolmInlineComposerPolicy.prepareSubmission(
                children: children,
                formKey: formKey,
                draftStore: draftStore,
                isEnglish: isEn
            )
            if !composerErrors.isEmpty {
                draftStore.setFieldErrors(composerErrors, for: formKey)
                HolmSensoryEngine.shared.play(.tick)
                return
            }
        }

        // Strict client-side numeric guard: block invalid text like "abc" or missing required numbers immediately.
        var localFieldErrors: [FieldError] = []
        for child in children {
            if case let .fieldInput(fieldProps) = child.kind,
               fieldProps.fieldType == .number || fieldProps.fieldType == .integer {
                let value = draftStore.value(for: formKey, field: fieldProps.field)
                if let err = HolmNumericInputValidator.validate(
                    value: value,
                    isInteger: fieldProps.fieldType == .integer,
                    required: fieldProps.required,
                    min: fieldProps.min,
                    max: fieldProps.max,
                    fieldName: fieldProps.field,
                    isEnglish: HolmKitL10n.isEnglish()
                ) {
                    localFieldErrors.append(FieldError(field: fieldProps.field, message: err))
                }
            }
        }
        if !localFieldErrors.isEmpty {
            draftStore.setFieldErrors(localFieldErrors, for: formKey)
            HolmSensoryEngine.shared.play(.tick)
            return
        }

        if context.store.currentIslandId == "decision_journal" && props.entity == "decision_entry" {
            draftStore.setValue(
                .int(Int64(decisionFollowupDays)),
                for: formKey,
                field: "_followup_days",
                nodeId: "_followup_days"
            )
        }

        let mediaField = SmartFormFieldMath.detectMediaField(in: children)
        var attachmentId = smartFormState.savedAttachmentId

        if let image = smartFormState.attachedImage,
           attachmentId == nil,
           let islandId = context.store.currentIslandId,
           let saveAttachment = smartFormHandler?.saveAttachment {
            do {
                let savedId = try await saveAttachment(islandId, image)
                smartFormState.recordSavedAttachmentId(savedId)
                attachmentId = savedId
            } catch {
                smartFormState.inlineNotice = HolmKitL10n.isEnglish()
                    ? "Could not save attached photo locally. Your record will still be saved."
                    : "图片未能写入本地存储，本次仍会保存记录内容。"
            }
        }

        if let attachmentId,
           let mediaField,
           SmartFormFieldMath.isEffectivelyEmpty(draftStore.value(for: formKey, field: mediaField.props.field)) {
            draftStore.setValue(
                .text(attachmentId),
                for: formKey,
                field: mediaField.props.field,
                nodeId: mediaField.nodeId
            )
        }

        await context.store.submitForm(
            form: props,
            viewId: context.viewId,
            formNodeId: node.irNodeId
        )

        let submitSucceeded = draftStore.draft(for: formKey).isEmpty
            && (draftStore.fieldErrors[formKey]?.isEmpty ?? true)
        if submitSucceeded {
            didSubmitSuccessfully = true
            if let attachmentId,
               let mediaField,
               props.mode == .edit,
               let recordId = props.recordId,
               let islandId = context.store.currentIslandId,
               let bindAttachment = smartFormHandler?.bindAttachment {
                try? await bindAttachment(islandId, props.entity, recordId, mediaField.props.field, attachmentId)
            }
            smartFormState.resetAfterSubmit()
            if props.presentation == .inlineComposer && props.collapsible {
                composerFocusedField = nil
                HolmReducedMotion.perform(.snappy(duration: 0.20), reduceMotion: reduceMotion) {
                    isComposerExpanded = false
                }
            }
            if props.presentation == .naturalDraft {
                naturalInputText = ""
                HolmReducedMotion.perform(.snappy(duration: 0.20), reduceMotion: reduceMotion) {
                    isNaturalPreviewExpanded = false
                }
            }
            onDidSubmitSuccess?()
        }
    }
}

public struct HolmFieldInputView: View {
    public let nodeId: String
    public let renderId: String
    public let props: FieldInputProps
    public let formKey: FormDraftKey
    public let context: RenderContext
    public let autoFocusOnAppear: Bool
    public let smartFormState: SmartFormState?
    public let compactMetaChrome: Bool
    public let resolvedErrorOverride: String?

    @FocusState private var isFocused: Bool
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(
        nodeId: String? = nil,
        renderId: String? = nil,
        props: FieldInputProps,
        formKey: FormDraftKey,
        context: RenderContext,
        autoFocusOnAppear: Bool = false,
        smartFormState: SmartFormState? = nil,
        compactMetaChrome: Bool = false,
        resolvedErrorOverride: String? = nil
    ) {
        let resolvedNodeId = nodeId ?? props.field
        self.nodeId = resolvedNodeId
        self.renderId = renderId ?? "\(formKey.viewId)#\(formKey.formNodeId)#\(resolvedNodeId)"
        self.props = props
        self.formKey = formKey
        self.context = context
        self.autoFocusOnAppear = autoFocusOnAppear
        self.smartFormState = smartFormState
        self.compactMetaChrome = compactMetaChrome
        self.resolvedErrorOverride = resolvedErrorOverride
    }

    private var draftStore: FormDraftStore {
        context.store.formDraftStore
    }

    private var errorText: String? {
        resolvedErrorOverride
            ?? draftStore.errorMessage(for: formKey, field: props.field)
            ?? draftStore.errorMessage(for: formKey, field: nodeId)
    }

    private var isEstimated: Bool {
        smartFormState?.isEstimated(props.field) ?? false
    }

    private var isShimmering: Bool {
        smartFormState?.isShimmering(props.field) ?? false
    }

    private var isEstimateExpanded: Bool {
        smartFormState?.expandedEstimateField == props.field
    }

    public var body: some View {
        // Item 99 A7 CompactForm: de-boxed flat layout — zero outer card-in-card borders by default.
        // Only highlight with 1.2s soft emerald fill + border on AI fill, or subtle red outline on error.
        let highlightFill: Color = isShimmering
            ? CapturePackPalette.softGreenFill(for: colorScheme)
            : Color.clear
        let highlightBorder: Color = {
            if errorText != nil { return Color.red.opacity(0.65) }
            if isShimmering { return CapturePackPalette.softGreenBorder(for: colorScheme) }
            return Color.clear
        }()
        let needsHighlightInset = isShimmering || errorText != nil

        VStack(alignment: .leading, spacing: compactMetaChrome ? 4 : 6) {
            if !compactMetaChrome {
                HStack(spacing: 4) {
                    Text(props.label)
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(.secondary)
                    if props.required {
                        Text("*")
                            .foregroundStyle(.red)
                    }
                    Spacer(minLength: 4)
                    if isEstimated, let smartFormState {
                        SmartFormEstimateBadge(isExpanded: isEstimateExpanded) {
                            HolmReducedMotion.perform(.easeOut(duration: 0.16), reduceMotion: reduceMotion) {
                                smartFormState.expandedEstimateField = isEstimateExpanded ? nil : props.field
                            }
                        }
                    }
                }
            }

            inputControl

            if isEstimated, isEstimateExpanded, let smartFormState {
                let note = smartFormState.estimationNote(for: props.field)
                let adjustments = smartFormState.adjustments(for: props.field)
                if (note?.isEmpty == false) || !adjustments.isEmpty {
                    SmartFormEstimatePopover(
                        note: note,
                        adjustments: adjustments,
                        onSelectAdjustment: { adj in
                            HolmReducedMotion.perform(.easeOut(duration: 0.15), reduceMotion: reduceMotion) {
                                smartFormState.applyQuickAdjustment(
                                    adj,
                                    props: props,
                                    nodeId: nodeId,
                                    formKey: formKey,
                                    draftStore: draftStore
                                )
                            }
                        }
                    )
                    .transition(.opacity)
                }
            }

            if let errorText {
                Text(errorText)
                    .font(.caption)
                    .foregroundStyle(.red)
            }
        }
        .padding(needsHighlightInset ? 6 : 0)
        .background(highlightFill, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                .strokeBorder(highlightBorder, lineWidth: isShimmering ? 1.5 : (errorText != nil ? 1 : 0))
        )
        .holmMotionAnimation(.easeOut(duration: 0.35), value: isShimmering)
        .onAppear {
            if autoFocusOnAppear, !context.isPreviewMode, !context.isSelectionMode {
                Task { @MainActor in
                    try? await Task.sleep(for: .milliseconds(60))
                    guard !context.isSelectionMode, !context.isPreviewMode else { return }
                    isFocused = true
                }
            }
        }
        .onChange(of: isFocused) { _, focused in
            context.store.setInputFocused(focused, renderId: renderId)
        }
        #if os(iOS)
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in
            if isFocused {
                isFocused = false
            }
        }
        #endif
        .onDisappear {
            context.store.setInputFocused(false, renderId: renderId)
        }
        // Selection mode never opens the keyboard / pickers; taps fall through to the host's gesture.
        .allowsHitTesting(!context.isSelectionMode)
    }

    @ViewBuilder
    private var inputControl: some View {
        switch props.fieldType {
        case .text:
            let binding = Binding<String>(
                get: { draftStore.value(for: formKey, field: props.field)?.stringValue ?? "" },
                set: {
                    draftStore.setValue(.text($0), for: formKey, field: props.field, nodeId: nodeId)
                    smartFormState?.markFieldManuallyEdited(props.field)
                }
            )
            if props.isMultilineText {
                let placeholderText = props.placeholder ?? props.label
                ZStack(alignment: .topLeading) {
                    if binding.wrappedValue.isEmpty {
                        Text(placeholderText)
                            .font(.body)
                            .foregroundStyle(.tertiary)
                            .allowsHitTesting(false)
                            .accessibilityHidden(true)
                    }
                    TextField("", text: binding, axis: .vertical)
                        .lineLimit(3...10)
                        .textFieldStyle(.plain)
                        .focused($isFocused)
                        .accessibilityLabel(placeholderText)
                }
                .frame(minHeight: 54, alignment: .topLeading)
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
                .background(
                    DesignTokens.surfaceBackground.opacity(colorScheme == .dark ? 0.55 : 0.75),
                    in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                        .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
                )
            } else {
                TextField(props.placeholder ?? props.label, text: binding)
                    .textFieldStyle(.roundedBorder)
                    .focused($isFocused)
            }

        case .integer:
            HolmNumericFieldControl(
                placeholder: props.placeholder ?? "0",
                isInteger: true,
                required: props.required,
                min: props.min,
                max: props.max,
                field: props.field,
                nodeId: nodeId,
                formKey: formKey,
                draftStore: draftStore,
                smartFormState: smartFormState,
                isFocused: $isFocused
            )

        case .number:
            HolmNumericFieldControl(
                placeholder: props.placeholder ?? "0",
                isInteger: false,
                required: props.required,
                min: props.min,
                max: props.max,
                field: props.field,
                nodeId: nodeId,
                formKey: formKey,
                draftStore: draftStore,
                smartFormState: smartFormState,
                isFocused: $isFocused
            )

        case let .enumOptions(options):
            let selectionBinding = Binding<String>(
                get: {
                    draftStore.value(for: formKey, field: props.field)?.stringValue
                        ?? options.first?.value
                        ?? ""
                },
                set: {
                    draftStore.setValue(.text($0), for: formKey, field: props.field, nodeId: nodeId)
                    smartFormState?.markFieldManuallyEdited(props.field)
                }
            )
            switch props.effectiveEnumStyle {
            case .segmented:
                Picker(props.label, selection: selectionBinding) {
                    ForEach(options, id: \.value) { option in
                        Text(option.label).tag(option.value)
                    }
                }
                .labelsHidden()
                .pickerStyle(.segmented)

            case .pills:
                HolmWrappingFlowLayout(horizontalSpacing: 6, verticalSpacing: 6) {
                    ForEach(options, id: \.value) { option in
                        let isSelected = selectionBinding.wrappedValue == option.value
                        Button {
                            guard !context.blocksBusinessInteraction else { return }
                            HolmSensoryEngine.shared.play(.tick)
                            selectionBinding.wrappedValue = option.value
                        } label: {
                            Text(option.label)
                                .font(.caption.weight(isSelected ? .semibold : .medium))
                                .padding(.horizontal, 10)
                                .padding(.vertical, 5)
                                .background(
                                    isSelected
                                        ? context.accentColor
                                        : DesignTokens.surfaceBackground.opacity(0.75),
                                    in: Capsule()
                                )
                                .overlay(
                                    Capsule()
                                        .strokeBorder(
                                            isSelected ? context.accentColor : DesignTokens.subtleBorder,
                                            lineWidth: 1
                                        )
                                )
                                .foregroundStyle(isSelected ? Color.white : Color.primary)
                        }
                        .buttonStyle(HolmFlatCapsuleButtonStyle())
                        .accessibilityLabel(option.label)
                        .accessibilityAddTraits(isSelected ? [.isSelected] : [])
                    }
                }

            default:
                Picker(props.label, selection: selectionBinding) {
                    ForEach(options, id: \.value) { option in
                        Text(option.label).tag(option.value)
                    }
                }
                .labelsHidden()
                .pickerStyle(.menu)
            }

        case .date, .datetime:
            DatePicker(
                props.label,
                selection: Binding(
                    get: {
                        draftStore.value(for: formKey, field: props.field)?.timestampDate ?? Date()
                    },
                    set: { date in
                        let ms = Int64(date.timeIntervalSince1970 * 1000)
                        draftStore.setValue(.timestampMs(ms), for: formKey, field: props.field, nodeId: nodeId)
                        smartFormState?.markFieldManuallyEdited(props.field)
                    }
                ),
                displayedComponents: props.fieldType == .date ? [.date] : [.date, .hourAndMinute]
            )
            .labelsHidden()

        case .toggle:
            Toggle(
                props.label,
                isOn: Binding(
                    get: { draftStore.value(for: formKey, field: props.field)?.boolValue ?? false },
                    set: {
                        draftStore.setValue(.bool($0), for: formKey, field: props.field, nodeId: nodeId)
                        smartFormState?.markFieldManuallyEdited(props.field)
                    }
                )
            )
        }
    }
}

public struct HolmErrorPlaceholderView: View {
    public let node: FlatResolvedNode
    public let props: ErrorPlaceholderProps
    public let context: RenderContext

    public init(node: FlatResolvedNode, props: ErrorPlaceholderProps, context: RenderContext) {
        self.node = node
        self.props = props
        self.context = context
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack(spacing: DesignTokens.Spacing.sm) {
                Image(systemName: IconRegistry.symbolName(for: "alert"))
                    .foregroundStyle(.orange)
                VStack(alignment: .leading, spacing: 2) {
                    Text(HolmKitL10n.isEnglish() ? "Couldn't display this section" : "这块内容暂时打不开")
                        .font(.subheadline.weight(.semibold))
                    Text(props.message)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }

            if !context.isPreviewMode, let handler = context.onRequestAiModify {
                Button {
                    guard !context.blocksBusinessInteraction else { return }
                    handler(node.irNodeId, props.suggestedFixPrompt)
                } label: {
                    Label(HolmKitL10n.isEnglish() ? "Try fixing it automatically" : "试着自动修一下", systemImage: "sparkles")
                        .font(.caption.weight(.semibold))
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
                .tint(.orange)
                .allowsHitTesting(!context.isSelectionMode)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(DesignTokens.Spacing.md)
        .background(Color.orange.opacity(0.1), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(Color.orange.opacity(0.35), lineWidth: 1)
        )
    }
}

/// Native segmented switcher bound to `IslandStore.viewState[stateKey]`.
///
/// Anti-bounce: the control owns `localSelection` so the thumb moves instantly. Incoming snapshot values
/// (`props.currentValue`) are only adopted when they agree with the store's newest local value; a late
/// snapshot produced by an older selection is ignored (the store's monotonic `snapshotSeq` gate already
/// drops out-of-order arenas, this closes the remaining window where an older-but-still-newest arena lands).
public struct HolmSegmentedControlView: View {
    public let node: FlatResolvedNode
    public let props: SegmentedControlProps
    public let context: RenderContext

    @State private var localSelection: String

    public init(node: FlatResolvedNode, props: SegmentedControlProps, context: RenderContext) {
        self.node = node
        self.props = props
        self.context = context
        _localSelection = State(initialValue: Self.normalizedValue(props.currentValue, options: props.options))
    }

    // MARK: Pure logic (unit-tested)

    /// Returns `value` if it is one of the options, otherwise the first option's value (or `""`).
    static func normalizedValue(_ value: String, options: [SegmentedOption]) -> String {
        if options.contains(where: { $0.value == value }) { return value }
        return options.first?.value ?? ""
    }

    /// Whether a user tap may write state. Ghost preview and selection mode never write.
    static func canCommit(context: RenderContext) -> Bool {
        !context.isPreviewMode && !context.isSelectionMode
    }

    /// Decides how to react to a newly delivered `currentValue`.
    /// - Returns: the new local selection, or `nil` to ignore the snapshot (identical or stale).
    static func reconciledSelection(
        local: String,
        incoming: String,
        storeValue: HolmValue?,
        options: [SegmentedOption]
    ) -> String? {
        let incomingValue = normalizedValue(incoming, options: options)
        if let storeText = storeValue?.stringValue,
           options.contains(where: { $0.value == storeText }),
           storeText != incomingValue {
            // The store already holds a newer user intent; this snapshot is stale.
            return nil
        }
        return incomingValue == local ? nil : incomingValue
    }

    /// Writes the new value through `IslandStore.updateState` (which sets `viewState` immediately and then
    /// reloads under the monotonic `snapshotSeq` gate). Returns `false` when blocked.
    @MainActor
    @discardableResult
    static func commitSelection(
        _ value: String,
        props: SegmentedControlProps,
        context: RenderContext
    ) async -> Bool {
        guard canCommit(context: context) else { return false }
        guard props.options.contains(where: { $0.value == value }) else { return false }
        await context.store.updateState(key: props.stateKey, value: .text(value), viewId: context.viewId)
        return true
    }

    // MARK: View

    private var effectiveSelection: String {
        Self.normalizedValue(localSelection, options: props.options)
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
            if let label = props.label, !label.isEmpty {
                Text(label)
                    .font(.subheadline.weight(.medium))
            }

            Picker(
                props.label ?? props.stateKey,
                selection: Binding(
                    get: { effectiveSelection },
                    set: { newValue in
                        guard Self.canCommit(context: context), newValue != localSelection else { return }
                        localSelection = newValue
                        Task {
                            await Self.commitSelection(newValue, props: props, context: context)
                        }
                    }
                )
            ) {
                ForEach(props.options, id: \.value) { option in
                    optionLabel(option).tag(option.value)
                }
            }
            .labelsHidden()
            .pickerStyle(.segmented)
            .allowsHitTesting(!context.isSelectionMode)
        }
        .onChange(of: props.currentValue) { _, incoming in
            if let next = Self.reconciledSelection(
                local: localSelection,
                incoming: incoming,
                storeValue: context.store.viewState[props.stateKey],
                options: props.options
            ) {
                localSelection = next
            }
        }
    }

    @ViewBuilder
    private func optionLabel(_ option: SegmentedOption) -> some View {
        #if os(iOS)
        // `icon` is iOS-only: macOS `NSSegmentedControl` renders `Label` inconsistently.
        if let icon = option.icon {
            Label(option.label, systemImage: IconRegistry.symbolName(for: icon))
        } else {
            Text(option.label)
        }
        #else
        Text(option.label)
        #endif
    }
}

public enum NumericDraftFormatter {
    public static func format(_ value: HolmValue?, isInteger: Bool) -> String {
        guard let value else { return "" }
        switch value {
        case .null:
            return ""
        case let .int(v):
            return String(v)
        case let .float(d):
            guard d.isFinite else { return "" }
            if isInteger || (d.truncatingRemainder(dividingBy: 1) == 0 && abs(d) <= Double(Int64.max)) {
                return String(Int64(d))
            }
            return String(d)
        case let .text(s):
            return s
        case let .bool(b):
            return b ? "1" : "0"
        case let .timestampMs(ms):
            return String(ms)
        }
    }

    public static func parse(_ raw: String, isInteger: Bool) -> HolmValue {
        let trimmed = raw.trimmingCharacters(in: .whitespaces)
        if trimmed.isEmpty {
            return .null
        }
        if isInteger {
            if let parsed = Int64(trimmed) {
                return .int(parsed)
            }
            return .text(raw)
        }
        if let parsed = Double(trimmed), parsed.isFinite {
            return .float(parsed)
        }
        return .text(raw)
    }

    /// Item114: reconcile the numeric control's local `rawText` with the shared
    /// draft value.
    ///
    /// A cleared draft (`nil` / `.null`, e.g. after a successful submit clears
    /// the form) must always empty the local text — even while the field is
    /// still focused — otherwise the just-submitted number stays on screen and
    /// looks like the form was never reset. For non-nil external values while
    /// the user is focused, return `nil` so in-progress typing is never clobbered.
    /// Otherwise return the formatted external value when it differs from the
    /// current text, or `nil` when already in sync (no state update needed).
    public static func reconcileRawText(
        externalValue: HolmValue?,
        currentRawText: String,
        isFocused: Bool,
        isInteger: Bool
    ) -> String? {
        switch externalValue {
        case .none, .some(.null):
            return currentRawText.isEmpty ? nil : ""
        case let .some(value):
            guard !isFocused else { return nil }
            let formatted = format(value, isInteger: isInteger)
            return formatted == currentRawText ? nil : formatted
        }
    }
}

private extension View {
    func holmKeyboardShortcut(_ parsed: ParsedKeyboardShortcut?, isEnabled: Bool) -> some View {
        keyboardShortcut(isEnabled ? parsed.map { KeyboardShortcut($0.key, modifiers: $0.modifiers) } : nil)
    }
}

/// Item 129 / R4-F01: pure guard that separates "user typed" from "reconciled from the draft store"
/// changes of `HolmNumericFieldControl.rawText`. A text change produced by external reconciliation
/// (e.g. `clearDraft` -> `rawText = ""`) must never be written back to `FormDraftStore` as `.null`.
public struct NumericExternalSyncGuard: Equatable, Sendable {
    public private(set) var pendingSyncedText: String?

    public init() {}

    /// Call right before assigning `rawText` from an external (draft store) value.
    public mutating func begin(syncedText: String) {
        pendingSyncedText = syncedText
    }

    /// Call from the `rawText` change handler. Returns `false` (and consumes the marker) when the
    /// change is the echo of an external sync; `true` for genuine user edits.
    public mutating func shouldWriteBack(newText: String) -> Bool {
        guard let pending = pendingSyncedText else { return true }
        pendingSyncedText = nil
        return pending != newText
    }
}

/// Pure numeric field validation preventing invalid text (e.g. `"abc"`, `"NaN"`) from slipping through.
public enum HolmNumericInputValidator {
    public static func validate(
        rawText: String,
        isInteger: Bool,
        required: Bool,
        min: Double? = nil,
        max: Double? = nil,
        fieldName: String = "",
        isEnglish: Bool = HolmKitL10n.isEnglish()
    ) -> String? {
        let trimmed = rawText.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            if required {
                let isAmount = fieldName.lowercased().contains("amount")
                if isEnglish {
                    return isAmount ? "Enter an amount, e.g. 28.5" : "Please enter a number"
                }
                return isAmount ? "请先填写金额，例如 28.5" : "请先填写数字"
            }
            return nil
        }

        let numericValue: Double
        if isInteger {
            guard let parsed = Int64(trimmed) else {
                return isEnglish
                    ? "Enter a valid whole number, e.g. 120"
                    : "请输入有效整数，例如 120"
            }
            numericValue = Double(parsed)
        } else {
            guard let parsed = Double(trimmed), parsed.isFinite else {
                let isAmount = fieldName.lowercased().contains("amount")
                if isEnglish {
                    return isAmount ? "Enter a valid amount, e.g. 28.5" : "Enter a valid number, e.g. 28.5"
                }
                return isAmount ? "请输入有效数字金额，例如 28.5" : "请输入有效数字，例如 28.5"
            }
            numericValue = parsed
        }

        if let min, min.isFinite, numericValue < min {
            let minText = min == min.rounded() ? String(Int(min)) : String(min)
            return isEnglish ? "Value must be at least \(minText)" : "数值不能小于 \(minText)"
        }
        if let max, max.isFinite, numericValue > max {
            let maxText = max == max.rounded() ? String(Int(max)) : String(max)
            return isEnglish ? "Value must be at most \(maxText)" : "数值不能大于 \(maxText)"
        }
        if fieldName.lowercased().contains("amount") && numericValue <= 0 {
            return isEnglish ? "Amount must be greater than 0" : "金额须大于 0"
        }
        return nil
    }

    public static func validate(
        value: HolmValue?,
        isInteger: Bool,
        required: Bool,
        min: Double? = nil,
        max: Double? = nil,
        fieldName: String = "",
        isEnglish: Bool = HolmKitL10n.isEnglish()
    ) -> String? {
        let raw = NumericDraftFormatter.format(value, isInteger: isInteger)
        return validate(
            rawText: raw,
            isInteger: isInteger,
            required: required,
            min: min,
            max: max,
            fieldName: fieldName,
            isEnglish: isEnglish
        )
    }
}

private struct HolmNumericFieldControl: View {
    let placeholder: String
    let isInteger: Bool
    let required: Bool
    let min: Double?
    let max: Double?
    let field: String
    let nodeId: String
    let formKey: FormDraftKey
    let draftStore: FormDraftStore
    let smartFormState: SmartFormState?
    @FocusState.Binding var isFocused: Bool

    @State private var rawText: String = ""
    @State private var hasHydrated: Bool = false
    @State private var inlineHint: String?
    /// Item 129 / R4-F01: tracks `rawText` values that were set by reconciling from the draft store
    /// (not typed by the user) so they are never echoed back into `FormDraftStore`.
    @State private var externalSyncGuard = NumericExternalSyncGuard()

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            TextField(placeholder, text: $rawText)
                .font(.system(.body, design: .monospaced).monospacedDigit())
                .textFieldStyle(.roundedBorder)
                .focused($isFocused)
                #if os(iOS)
                .keyboardType(isInteger ? .numberPad : .decimalPad)
                #endif
                .accessibilityValue(inlineHint ?? rawText)
                .onAppear {
                    let initial = NumericDraftFormatter.format(
                        draftStore.value(for: formKey, field: field),
                        isInteger: isInteger
                    )
                    rawText = initial
                    hasHydrated = true
                }
                .onChange(of: draftStore.value(for: formKey, field: field)) { _, newValue in
                    guard let reconciled = NumericDraftFormatter.reconcileRawText(
                        externalValue: newValue,
                        currentRawText: rawText,
                        isFocused: isFocused,
                        isInteger: isInteger
                    ) else { return }
                    externalSyncGuard.begin(syncedText: reconciled)
                    rawText = reconciled
                }
                .onChange(of: rawText) { _, newText in
                    guard hasHydrated else { return }
                    guard externalSyncGuard.shouldWriteBack(newText: newText) else {
                        let trimmed = newText.trimmingCharacters(in: .whitespacesAndNewlines)
                        if trimmed.isEmpty { inlineHint = nil }
                        return
                    }
                    let parsed = NumericDraftFormatter.parse(newText, isInteger: isInteger)
                    draftStore.setValue(
                        parsed,
                        for: formKey,
                        field: field,
                        nodeId: nodeId
                    )
                    smartFormState?.markFieldManuallyEdited(field)
                    let trimmed = newText.trimmingCharacters(in: .whitespacesAndNewlines)
                    if trimmed.isEmpty {
                        inlineHint = nil
                    } else {
                        inlineHint = HolmNumericInputValidator.validate(
                            rawText: newText,
                            isInteger: isInteger,
                            required: required,
                            min: min,
                            max: max,
                            fieldName: field
                        )
                    }
                }
                .onChange(of: isFocused) { wasFocused, nowFocused in
                    if wasFocused && !nowFocused {
                        inlineHint = HolmNumericInputValidator.validate(
                            rawText: rawText,
                            isInteger: isInteger,
                            required: required,
                            min: min,
                            max: max,
                            fieldName: field
                        )
                    }
                }

            if let inlineHint,
               draftStore.errorMessage(for: formKey, field: field) == nil {
                Text(inlineHint)
                    .font(.caption)
                    .foregroundStyle(.red)
                    .accessibilityLabel(inlineHint)
            }
        }
    }
}

private extension View {
    @ViewBuilder
    func holmFormSubmitShortcut(isEnabled: Bool) -> some View {
        if isEnabled {
            self.keyboardShortcut(.return, modifiers: .command)
        } else {
            self
        }
    }

    @ViewBuilder
    func holmFormCancelShortcut(isEnabled: Bool) -> some View {
        if isEnabled {
            self.keyboardShortcut(.escape, modifiers: [])
        } else {
            self
        }
    }
}
