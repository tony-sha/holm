import SwiftUI

public struct HolmActionChipsView: View {
    public let node: FlatResolvedNode
    public let props: ActionChipsProps
    public let context: RenderContext

    public init(node: FlatResolvedNode, props: ActionChipsProps, context: RenderContext) {
        self.node = node
        self.props = props
        self.context = context
    }

    public var body: some View {
        let childContext = context.entering(node)
        let content = HStack(spacing: DesignTokens.Spacing.sm) {
            ForEach(context.children(of: node), id: \.renderId) { child in
                ArenaNodeView(node: child, context: childContext)
            }
        }
        if props.scrollable {
            ScrollView(.horizontal, showsIndicators: false) {
                content
                    .padding(.vertical, 2)
            }
        } else {
            content
        }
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
                base.buttonStyle(.borderedProminent).tint(context.accentColor)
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

    public var body: some View {
        Button {
            guard !context.blocksBusinessInteraction else { return }
            Task {
                await context.triggerAction(props.action)
            }
        } label: {
            Image(systemName: IconRegistry.symbolName(for: props.icon))
                .foregroundStyle(props.disabled ? .secondary : DesignTokens.toneColor(props.tone, accent: context.accentColor))
        }
        .disabled(props.disabled)
        .allowsHitTesting(!context.isSelectionMode)
        .accessibilityLabel(props.accessibilityLabel)
        .help(parsedShortcut.map { "\(props.accessibilityLabel) (\($0.displayBadge))" } ?? props.accessibilityLabel)
        .holmKeyboardShortcut(parsedShortcut, isEnabled: isShortcutActive)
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
        .onDisappear {
            context.store.setInputFocused(false, renderId: renderId)
        }
    }
}

public struct HolmFormView: View {
    public let node: FlatResolvedNode
    public let props: FormProps
    public let context: RenderContext

    @State private var smartFormState = SmartFormState()
    @Environment(\.holmSmartFormFillHandler) private var smartFormHandler

    public init(node: FlatResolvedNode, props: FormProps, context: RenderContext) {
        self.node = node
        self.props = props
        self.context = context
    }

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

    private var formErrorText: String? {
        context.store.formDraftStore.errorMessage(for: formKey, field: "_form")
    }

    public var body: some View {
        // `HolmFormView` renders `HolmFieldInputView` directly (bypassing `ArenaNodeView`), so it must
        // attach the anchor modifier itself with the child-level context.
        let childContext = context.entering(node)
        let children = context.children(of: node)
        let autoFocusId = firstEditableFieldRenderId
        let showSmartFillBar = !context.isPreviewMode && !context.isSelectionMode && hasFieldInputs(in: children)
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.md) {
            if showSmartFillBar {
                SmartFormFillBar(
                    form: props,
                    formKey: formKey,
                    children: children,
                    context: childContext,
                    state: smartFormState
                )
            }

            ForEach(children, id: \.renderId) { child in
                if case let .fieldInput(fieldProps) = child.kind {
                    HolmFieldInputView(
                        nodeId: child.irNodeId,
                        renderId: child.renderId,
                        props: fieldProps,
                        formKey: formKey,
                        context: childContext,
                        autoFocusOnAppear: child.renderId == autoFocusId,
                        smartFormState: showSmartFillBar ? smartFormState : nil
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

            if let attachedImage = smartFormState.attachedImage, !context.isPreviewMode {
                SmartFormAttachmentStrip(
                    image: attachedImage,
                    onRemove: {
                        smartFormState.removeAttachedImage()
                    }
                )
            }

            if let formErrorText, !formErrorText.isEmpty {
                HStack(alignment: .top, spacing: DesignTokens.Spacing.sm) {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundStyle(.red)
                    Text(formErrorText)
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

            Button {
                guard !context.blocksBusinessInteraction else { return }
                Self.backfillUntouchedControlDefaults(
                    children: children,
                    formKey: formKey,
                    draftStore: context.store.formDraftStore
                )
                Task { @MainActor in
                    await handleSubmit(children: children)
                }
            } label: {
                Text(props.submitLabel)
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .tint(context.accentColor)
            .padding(.top, DesignTokens.Spacing.xs)
            .allowsHitTesting(!context.isSelectionMode)
            .holmFormSubmitShortcut(
                isEnabled: !context.isShortcutSuppressed && !context.isSelectionMode && !context.isPreviewMode
            )
        }
        .onAppear {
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
    }

    @MainActor
    private func handleSubmit(children: [FlatResolvedNode]) async {
        let draftStore = context.store.formDraftStore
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
            if let attachmentId,
               let mediaField,
               props.mode == .edit,
               let recordId = props.recordId,
               let islandId = context.store.currentIslandId,
               let bindAttachment = smartFormHandler?.bindAttachment {
                try? await bindAttachment(islandId, props.entity, recordId, mediaField.props.field, attachmentId)
            }
            smartFormState.resetAfterSubmit()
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

    @FocusState private var isFocused: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(
        nodeId: String? = nil,
        renderId: String? = nil,
        props: FieldInputProps,
        formKey: FormDraftKey,
        context: RenderContext,
        autoFocusOnAppear: Bool = false,
        smartFormState: SmartFormState? = nil
    ) {
        let resolvedNodeId = nodeId ?? props.field
        self.nodeId = resolvedNodeId
        self.renderId = renderId ?? "\(formKey.viewId)#\(formKey.formNodeId)#\(resolvedNodeId)"
        self.props = props
        self.formKey = formKey
        self.context = context
        self.autoFocusOnAppear = autoFocusOnAppear
        self.smartFormState = smartFormState
    }

    private var draftStore: FormDraftStore {
        context.store.formDraftStore
    }

    private var errorText: String? {
        draftStore.errorMessage(for: formKey, field: props.field)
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
        let cardFill: Color = isShimmering
            ? context.accentColor.opacity(0.06)
            : DesignTokens.surfaceBackground.opacity(0.6)
        let cardBorder: Color = {
            if errorText != nil { return Color.red.opacity(0.75) }
            if isShimmering { return context.accentColor.opacity(0.32) }
            return DesignTokens.subtleBorder
        }()

        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 4) {
                Text(props.label)
                    .font(.subheadline.weight(.medium))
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
        .padding(DesignTokens.Spacing.sm)
        .background(cardFill, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                .strokeBorder(cardBorder, lineWidth: 1)
        )
        .holmMotionAnimation(.easeOut(duration: 0.3), value: isShimmering)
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
            TextField(
                props.placeholder ?? props.label,
                text: Binding(
                    get: { draftStore.value(for: formKey, field: props.field)?.stringValue ?? "" },
                    set: {
                        draftStore.setValue(.text($0), for: formKey, field: props.field, nodeId: nodeId)
                        smartFormState?.markFieldManuallyEdited(props.field)
                    }
                )
            )
            .textFieldStyle(.roundedBorder)
            .focused($isFocused)

        case .integer:
            HolmNumericFieldControl(
                placeholder: props.placeholder ?? "0",
                isInteger: true,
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
                field: props.field,
                nodeId: nodeId,
                formKey: formKey,
                draftStore: draftStore,
                smartFormState: smartFormState,
                isFocused: $isFocused
            )

        case let .enumOptions(options):
            Picker(
                props.label,
                selection: Binding(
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
            ) {
                ForEach(options, id: \.value) { option in
                    Text(option.label).tag(option.value)
                }
            }
            .labelsHidden()
            .pickerStyle(.menu)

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
                    Text("组件渲染降级 (\(props.code))")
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
                    Label("一键让 Shaper 修复", systemImage: "sparkles")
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
}

private extension View {
    func holmKeyboardShortcut(_ parsed: ParsedKeyboardShortcut?, isEnabled: Bool) -> some View {
        keyboardShortcut(isEnabled ? parsed.map { KeyboardShortcut($0.key, modifiers: $0.modifiers) } : nil)
    }
}

private struct HolmNumericFieldControl: View {
    let placeholder: String
    let isInteger: Bool
    let field: String
    let nodeId: String
    let formKey: FormDraftKey
    let draftStore: FormDraftStore
    let smartFormState: SmartFormState?
    @FocusState.Binding var isFocused: Bool

    @State private var rawText: String = ""

    var body: some View {
        TextField(placeholder, text: $rawText)
            .textFieldStyle(.roundedBorder)
            .focused($isFocused)
            #if os(iOS)
            .keyboardType(isInteger ? .numberPad : .decimalPad)
            #endif
            .onAppear {
                rawText = NumericDraftFormatter.format(
                    draftStore.value(for: formKey, field: field),
                    isInteger: isInteger
                )
            }
            .onChange(of: draftStore.value(for: formKey, field: field)) { _, newValue in
                guard !isFocused else { return }
                let formatted = NumericDraftFormatter.format(newValue, isInteger: isInteger)
                if rawText != formatted {
                    rawText = formatted
                }
            }
            .onChange(of: rawText) { _, newText in
                guard isFocused else { return }
                draftStore.setValue(
                    NumericDraftFormatter.parse(newText, isInteger: isInteger),
                    for: formKey,
                    field: field,
                    nodeId: nodeId
                )
                smartFormState?.markFieldManuallyEdited(field)
            }
    }
}

private extension View {
    @ViewBuilder
    func holmFormSubmitShortcut(isEnabled: Bool) -> some View {
        #if os(macOS)
        if isEnabled {
            self.keyboardShortcut(.return, modifiers: .command)
        } else {
            self
        }
        #else
        self
        #endif
    }
}
