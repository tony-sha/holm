import SwiftUI

/// Cross-platform native SwiftUI view rendering an active external assistant decision request.
///
/// Designed for floating macOS panels (`540 × 620`) and cleanly compilable on iOS as well.
/// Uses plain, human-friendly bilingual copy with zero engineering jargon.
public struct McpDecisionPanelView: View {
    @Bindable public var coordinator: McpDecisionPanelCoordinator
    public let isEnglish: Bool

    public init(coordinator: McpDecisionPanelCoordinator, isEnglish: Bool) {
        self.coordinator = coordinator
        self.isEnglish = isEnglish
    }

    public var body: some View {
        Group {
            if let request = coordinator.activeRequest,
               let payload = coordinator.activePayload {
                panelContent(request: request, payload: payload)
            } else {
                emptyPlaceholder
            }
        }
        .background(panelBackgroundColor)
    }

    private func panelContent(
        request: McpPanelRequestRecord,
        payload: McpPanelPayload
    ) -> some View {
        VStack(spacing: 0) {
            headerBar(request: request, payload: payload)
                .padding(.horizontal, 20)
                .padding(.top, 16)
                .padding(.bottom, 12)

            Divider()

            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    if !payload.summary.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        Text(payload.summary)
                            .font(.callout)
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }

                    if !payload.degradedComponents.isEmpty {
                        degradedNotice(count: payload.degradedComponents.count)
                    }

                    ForEach(Array(payload.sections.enumerated()), id: \.offset) { idx, section in
                        sectionCard(section, sectionIndex: idx, requestId: request.requestId)
                    }

                    if !payload.fields.isEmpty {
                        fieldsBlock(requestId: request.requestId, fields: payload.fields)
                    }

                    if payload.allowComment {
                        commentBlock(requestId: request.requestId)
                    }

                    if let errorBanner = coordinator.errorBanner {
                        HStack(spacing: 8) {
                            Image(systemName: "exclamationmark.triangle.fill")
                                .foregroundStyle(.red)
                            Text(errorBanner)
                                .font(.caption)
                                .foregroundStyle(.red)
                        }
                        .padding(10)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(Color.red.opacity(0.09), in: RoundedRectangle(cornerRadius: 8))
                    }
                }
                .padding(.horizontal, 20)
                .padding(.vertical, 16)
            }

            Divider()

            footerBar(payload: payload)
                .padding(.horizontal, 20)
                .padding(.vertical, 13)
        }
    }

    // MARK: - Header

    private func headerBar(
        request: McpPanelRequestRecord,
        payload: McpPanelPayload
    ) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                clientPill(name: request.clientName)
                if let preset = payload.preset, let presetInfo = presetBadgePresentation(preset) {
                    presetEyebrowPill(presetInfo)
                } else {
                    panelKindBadge(kind: payload.panelKind)
                }
                Spacer(minLength: 8)

                if coordinator.pendingRequests.count > 1 {
                    queueStepper
                }

                countdownPill(seconds: coordinator.activeRemainingSeconds)
            }

            HStack(alignment: .firstTextBaseline, spacing: 10) {
                Text(payload.title)
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(.primary)
                    .fixedSize(horizontal: false, vertical: true)

                Spacer(minLength: 6)

                if let islandId = request.islandId ?? payload.islandId, !islandId.isEmpty {
                    Button {
                        coordinator.openActiveIsland()
                    } label: {
                        Label(
                            isEnglish ? "Open Island" : "打开小岛",
                            systemImage: "arrow.up.right.square"
                        )
                        .font(.caption.weight(.medium))
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                }
            }
        }
    }

    private func clientPill(name: String) -> some View {
        HStack(spacing: 5) {
            Image(systemName: "sparkles")
                .font(.caption2.weight(.semibold))
            Text(friendlyClientName(name))
                .font(.caption.weight(.medium))
                .lineLimit(1)
        }
        .foregroundStyle(DesignTokens.Brand.pineAccent)
        .padding(.horizontal, 9)
        .padding(.vertical, 4)
        .background(DesignTokens.Brand.pineMist, in: Capsule())
    }

    private func presetBadgePresentation(_ preset: String) -> (label: String, icon: String, color: Color)? {
        switch preset {
        case "compare_options":
            return (isEnglish ? "Compare Options" : "方案对比", "square.split.2x1", DesignTokens.Brand.pineAccent)
        case "visual_qa":
            return (isEnglish ? "Visual QA" : "视觉验收", "viewfinder", DesignTokens.toneColor(.accent))
        case "blast_radius_gate":
            return (isEnglish ? "Blast Radius Gate" : "高风险门禁", "shield.lefthalf.filled", DesignTokens.toneColor(.critical))
        case "architecture_brief":
            return (isEnglish ? "Architecture Brief" : "架构评审", "point.3.connected.trianglepath.dotted", DesignTokens.toneColor(.positive))
        default:
            return nil
        }
    }

    private func presetEyebrowPill(_ info: (label: String, icon: String, color: Color)) -> some View {
        HStack(spacing: 4) {
            Image(systemName: info.icon)
                .font(.caption2.weight(.semibold))
            Text(info.label)
                .font(.caption.weight(.semibold))
                .lineLimit(1)
        }
        .foregroundStyle(info.color)
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
        .background(info.color.opacity(0.12), in: Capsule())
    }

    private func panelKindBadge(kind: String) -> some View {
        let info = panelKindPresentation(kind)
        return Text(info.label)
            .font(.caption.weight(.medium))
            .foregroundStyle(info.color)
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .background(info.color.opacity(0.12), in: Capsule())
    }

    private var queueStepper: some View {
        HStack(spacing: 2) {
            Button {
                coordinator.selectPrevious()
            } label: {
                Image(systemName: "chevron.left")
                    .font(.caption2.weight(.semibold))
                    .frame(width: 20, height: 20)
            }
            .buttonStyle(.plain)
            .disabled(coordinator.activeIndex <= 0)
            .opacity(coordinator.activeIndex <= 0 ? 0.35 : 1.0)
            .accessibilityLabel(isEnglish ? "Previous request" : "上一条请求")

            Text("\(coordinator.activeIndex + 1) / \(coordinator.pendingRequests.count)")
                .font(.caption.monospacedDigit().weight(.medium))
                .foregroundStyle(.secondary)
                .padding(.horizontal, 3)

            Button {
                coordinator.selectNext()
            } label: {
                Image(systemName: "chevron.right")
                    .font(.caption2.weight(.semibold))
                    .frame(width: 20, height: 20)
            }
            .buttonStyle(.plain)
            .disabled(coordinator.activeIndex >= coordinator.pendingRequests.count - 1)
            .opacity(coordinator.activeIndex >= coordinator.pendingRequests.count - 1 ? 0.35 : 1.0)
            .accessibilityLabel(isEnglish ? "Next request" : "下一条请求")
        }
        .padding(.horizontal, 6)
        .padding(.vertical, 2)
        .background(cardBackgroundColor, in: Capsule())
        .overlay(Capsule().strokeBorder(hairlineBorderColor, lineWidth: 1))
    }

    private func countdownPill(seconds: Int) -> some View {
        let mins = seconds / 60
        let secs = seconds % 60
        let formatted = String(format: "%02d:%02d", mins, secs)
        let tint: Color = if seconds <= 10 {
            .red
        } else if seconds <= 30 {
            .orange
        } else {
            .secondary
        }
        return HStack(spacing: 4) {
            Image(systemName: "timer")
                .font(.caption2)
            Text(formatted)
                .font(.caption.monospacedDigit().weight(.medium))
        }
        .foregroundStyle(tint)
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
        .background(tint.opacity(0.10), in: Capsule())
    }

    // MARK: - Structured Sections

    @ViewBuilder
    private func sectionCard(_ section: McpPanelSection, sectionIndex: Int, requestId: String) -> some View {
        let sectionKind = section.kind?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let secId = section.resolvedId(at: sectionIndex)
        if sectionKind == "code_diff", let spec = section.codeDiff {
            let props = DevPrimitivePayloadParser.parseCodeDiff(
                title: section.title.isEmpty ? nil : section.title,
                filePath: spec.filePath,
                language: spec.language,
                diffText: spec.diffText,
                beforeText: spec.beforeText,
                afterText: spec.afterText
            )
            HolmCodeDiffView(props: props)
        } else if sectionKind == "log_stream", let spec = section.logStream {
            let props = DevPrimitivePayloadParser.parseLogStream(
                title: section.title.isEmpty ? nil : section.title,
                entries: spec.entries,
                rawLog: spec.rawLog,
                defaultCollapsed: spec.defaultCollapsed ?? false
            )
            HolmLogStreamView(props: props)
        } else if sectionKind == "json_tree", let spec = section.jsonTree {
            let props = DevPrimitivePayloadParser.parseJsonTree(
                title: section.title.isEmpty ? nil : section.title,
                jsonText: spec.jsonText,
                initialExpandDepth: spec.initialExpandDepth ?? 2
            )
            HolmJsonTreeView(props: props)
        } else if sectionKind == "artifact_canvas", let spec = section.artifactCanvas {
            let props = ArtifactCanvasProps(
                title: section.title.isEmpty ? nil : section.title,
                mode: spec.mode ?? "single",
                items: spec.items,
                checks: spec.checks,
                allowPinAnnotations: spec.allowPinAnnotations ?? true
            )
            HolmArtifactCanvasView(
                props: props,
                sectionId: secId,
                annotations: coordinator.annotations(for: requestId),
                onAddAnnotation: { coordinator.addAnnotation($0, for: requestId) },
                onRemoveAnnotation: { coordinator.removeAnnotation($0, for: requestId) },
                isEnglish: isEnglish
            )
        } else if sectionKind == "node_graph", let spec = section.nodeGraph {
            let props = NodeGraphProps(
                title: section.title.isEmpty ? nil : section.title,
                layout: spec.layout ?? "dag",
                direction: spec.direction ?? "lr",
                nodes: spec.nodes,
                edges: spec.edges,
                layerCount: max(1, (spec.nodes.map(\.layer).max() ?? 0) + 1),
                selectable: spec.selectable ?? false
            )
            HolmNodeGraphView(
                props: props,
                sectionId: secId,
                selectedNodeIds: coordinator.selectedIds(for: requestId, sectionId: secId),
                annotations: coordinator.annotations(for: requestId),
                onToggleNodeSelection: { nodeId in
                    coordinator.toggleSelection(optionId: nodeId, sectionId: secId, multi: true, for: requestId)
                },
                onAddAnnotation: { coordinator.addAnnotation($0, for: requestId) },
                isEnglish: isEnglish
            )
        } else if sectionKind == "interval_track", let spec = section.intervalTrack {
            let maxEnd = spec.intervals.map { $0.startMs &+ $0.durationMs }.max() ?? 1
            let props = IntervalTrackProps(
                title: section.title.isEmpty ? nil : section.title,
                mode: spec.mode ?? "waterfall",
                totalMs: max(spec.totalMs ?? maxEnd, maxEnd, 1),
                unitLabel: spec.unitLabel,
                intervals: spec.intervals
            )
            HolmIntervalTrackView(
                props: props,
                sectionId: secId,
                annotations: coordinator.annotations(for: requestId),
                onAddAnnotation: { coordinator.addAnnotation($0, for: requestId) },
                isEnglish: isEnglish
            )
        } else if sectionKind == "choice_cards", let spec = section.choiceCards {
            let isMulti = spec.selectionMode?.lowercased() == "multi"
            HolmChoiceCardsView(
                title: section.title.isEmpty ? nil : section.title,
                spec: spec,
                selectedIds: coordinator.selectedIds(for: requestId, sectionId: secId),
                customText: coordinator.customChoiceText(for: requestId, sectionId: secId),
                onToggleOption: { optId in
                    coordinator.toggleSelection(
                        optionId: optId,
                        sectionId: secId,
                        multi: isMulti,
                        for: requestId
                    )
                },
                onCustomTextChanged: { text in
                    coordinator.setCustomChoiceText(
                        text,
                        sectionId: secId,
                        multi: isMulti,
                        for: requestId
                    )
                },
                isEnglish: isEnglish
            )
        } else {
            VStack(alignment: .leading, spacing: 8) {
                if !section.title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    Text(section.title)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(DesignTokens.Brand.inkPrimary)
                }

                VStack(spacing: 6) {
                    ForEach(Array(section.items.enumerated()), id: \.offset) { idx, item in
                        if idx > 0 {
                            Divider().opacity(0.5)
                        }
                        HStack(alignment: .firstTextBaseline, spacing: 10) {
                            Text(item.label)
                                .font(.callout)
                                .foregroundStyle(DesignTokens.Brand.inkSecondary)
                                .frame(minWidth: 96, alignment: .leading)
                            Spacer(minLength: 8)
                            toneValueView(value: item.value, tone: item.tone)
                        }
                    }
                }
            }
            .padding(13)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(cardBackgroundColor, in: RoundedRectangle(cornerRadius: 10))
            .overlay(
                RoundedRectangle(cornerRadius: 10)
                    .strokeBorder(hairlineBorderColor, lineWidth: 1)
            )
        }
    }

    private func toneValueView(value: String, tone: McpPanelTone) -> some View {
        let color = toneColor(tone)
        return HStack(spacing: 5) {
            if tone != .neutral {
                Circle()
                    .fill(color)
                    .frame(width: 6, height: 6)
            }
            Text(value)
                .font(.callout.weight(tone == .neutral ? .medium : .semibold))
                .foregroundStyle(tone == .neutral ? .primary : color)
                .multilineTextAlignment(.trailing)
        }
    }

    private func degradedNotice(count: Int) -> some View {
        HStack(spacing: 7) {
            Image(systemName: "info.circle")
                .font(.caption)
                .foregroundStyle(.secondary)
            Text(
                isEnglish
                    ? "\(count) unsupported media item(s) were simplified for local display."
                    : "已将 \(count) 项不支持的媒体内容简化为本地展示。"
            )
            .font(.caption)
            .foregroundStyle(.secondary)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(cardBackgroundColor, in: RoundedRectangle(cornerRadius: 8))
    }

    // MARK: - Interactive Fields

    private func fieldsBlock(requestId: String, fields: [McpPanelField]) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            ForEach(fields) { field in
                fieldControl(requestId: requestId, field: field)
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(cardBackgroundColor, in: RoundedRectangle(cornerRadius: 10))
        .overlay(
            RoundedRectangle(cornerRadius: 10)
                .strokeBorder(hairlineBorderColor, lineWidth: 1)
        )
    }

    private func fieldControl(requestId: String, field: McpPanelField) -> some View {
        let errorText = coordinator.fieldErrorsByRequestId[requestId]?[field.id]
        return VStack(alignment: .leading, spacing: 6) {
            if field.fieldType != .bool {
                HStack(spacing: 4) {
                    Text(field.label)
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(.primary)
                    if field.required {
                        Text("*")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.red)
                    }
                    if field.fieldType == .number, let hint = numberRangeHint(min: field.min, max: field.max) {
                        Spacer()
                        Text(hint)
                            .font(.caption2.monospacedDigit())
                            .foregroundStyle(.secondary)
                    }
                }
            }

            switch field.fieldType {
            case .text:
                TextField(
                    field.placeholder ?? (isEnglish ? "Enter value" : "请输入内容"),
                    text: textBinding(requestId: requestId, field: field)
                )
                .textFieldStyle(.roundedBorder)

            case .multiline:
                TextField(
                    field.placeholder ?? (isEnglish ? "Enter details" : "请输入详细说明"),
                    text: textBinding(requestId: requestId, field: field),
                    axis: .vertical
                )
                .lineLimit(3...5)
                .textFieldStyle(.roundedBorder)

            case .number:
                TextField(
                    field.placeholder ?? "0",
                    text: textBinding(requestId: requestId, field: field)
                )
                .font(.body.monospacedDigit())
                .textFieldStyle(.roundedBorder)

            case .bool:
                HStack(spacing: 10) {
                    HStack(spacing: 4) {
                        Text(field.label)
                            .font(.subheadline.weight(.medium))
                        if field.required {
                            Text("*")
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(.red)
                        }
                    }
                    Spacer(minLength: 8)
                    Toggle("", isOn: boolBinding(requestId: requestId, field: field))
                        .labelsHidden()
                        .toggleStyle(.switch)
                        .tint(DesignTokens.Brand.pineAccent)
                }

            case .enum:
                enumControl(requestId: requestId, field: field)
            }

            if let errorText {
                Text(errorText)
                    .font(.caption)
                    .foregroundStyle(.red)
            }
        }
    }

    @ViewBuilder
    private func enumControl(requestId: String, field: McpPanelField) -> some View {
        let selection = textBinding(requestId: requestId, field: field)
        let optionCount = field.options.count

        if optionCount >= 2 && optionCount <= 3 {
            Picker(field.label, selection: selection) {
                ForEach(field.options) { opt in
                    Text(opt.label).tag(opt.value)
                }
            }
            .labelsHidden()
            .pickerStyle(.segmented)
        } else if optionCount >= 4 && optionCount <= 7 {
            LazyVGrid(
                columns: [GridItem(.adaptive(minimum: 112), spacing: 8)],
                alignment: .leading,
                spacing: 8
            ) {
                ForEach(field.options) { opt in
                    let isSelected = selection.wrappedValue == opt.value
                    Button {
                        coordinator.setTextDraft(opt.value, for: requestId, fieldId: field.id)
                    } label: {
                        Text(opt.label)
                            .font(.caption.weight(isSelected ? .semibold : .medium))
                            .lineLimit(1)
                            .frame(maxWidth: .infinity)
                            .padding(.horizontal, 10)
                            .padding(.vertical, 7)
                            .background(
                                isSelected ? DesignTokens.Brand.pineAccent : panelBackgroundColor,
                                in: RoundedRectangle(cornerRadius: 8)
                            )
                            .foregroundStyle(isSelected ? DesignTokens.Brand.pineForeground : DesignTokens.Brand.inkPrimary)
                            .overlay(
                                RoundedRectangle(cornerRadius: 8)
                                    .strokeBorder(
                                        isSelected ? DesignTokens.Brand.pineAccent : hairlineBorderColor,
                                        lineWidth: 1
                                    )
                            )
                    }
                    .buttonStyle(.plain)
                }
            }
        } else {
            Picker(field.label, selection: selection) {
                ForEach(field.options) { opt in
                    Text(opt.label).tag(opt.value)
                }
            }
            .labelsHidden()
            .pickerStyle(.menu)
        }
    }

    private func commentBlock(requestId: String) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(isEnglish ? "Optional note" : "补充说明（可选）")
                .font(.caption.weight(.medium))
                .foregroundStyle(.secondary)
            TextField(
                isEnglish ? "Add context for the assistant…" : "写给助手的补充说明…",
                text: Binding(
                    get: { coordinator.commentByRequestId[requestId] ?? "" },
                    set: { coordinator.setComment($0, for: requestId) }
                ),
                axis: .vertical
            )
            .lineLimit(2...3)
            .textFieldStyle(.roundedBorder)
        }
    }

    // MARK: - Footer

    private func footerBar(payload: McpPanelPayload) -> some View {
        HStack(spacing: 10) {
            Button(role: .cancel) {
                Task { await coordinator.cancelActiveRequest() }
            } label: {
                HStack(spacing: 5) {
                    Text(isEnglish ? "Cancel" : "取消")
                    Text("Esc")
                        .font(.caption2.monospaced())
                        .foregroundStyle(.secondary)
                }
            }
            .buttonStyle(.bordered)
            .keyboardShortcut(.cancelAction)
            .disabled(coordinator.isSubmitting)

            Spacer(minLength: 8)

            ForEach(payload.actions) { action in
                actionButton(action)
            }
        }
    }

    @ViewBuilder
    private func actionButton(_ action: McpPanelAction) -> some View {
        switch action.style {
        case .primary:
            Button {
                Task { await coordinator.submitAction(action, isEnglish: isEnglish) }
            } label: {
                HStack(spacing: 6) {
                    Text(action.label)
                        .font(.callout.weight(.semibold))
                    Text("⌘↵")
                        .font(.caption2.monospaced())
                        .opacity(0.88)
                }
                .foregroundStyle(DesignTokens.Brand.pineForeground)
                .padding(.horizontal, 14)
                .padding(.vertical, 6)
                .background(
                    DesignTokens.Brand.pineAccent.opacity(coordinator.isSubmitting ? 0.55 : 1.0),
                    in: RoundedRectangle(cornerRadius: 7)
                )
            }
            .buttonStyle(.plain)
            .keyboardShortcut(.defaultAction)
            .disabled(coordinator.isSubmitting)

        case .destructive:
            Button(role: .destructive) {
                Task { await coordinator.submitAction(action, isEnglish: isEnglish) }
            } label: {
                Text(action.label)
                    .foregroundStyle(.red)
            }
            .buttonStyle(.bordered)
            .disabled(coordinator.isSubmitting)

        case .secondary:
            Button {
                Task { await coordinator.submitAction(action, isEnglish: isEnglish) }
            } label: {
                Text(action.label)
            }
            .buttonStyle(.bordered)
            .disabled(coordinator.isSubmitting)
        }
    }

    private var emptyPlaceholder: some View {
        VStack(spacing: 8) {
            Image(systemName: "checkmark.circle")
                .font(.title2)
                .foregroundStyle(.secondary)
            Text(isEnglish ? "No pending requests" : "暂无待处理请求")
                .font(.callout)
                .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(32)
    }

    // MARK: - Bindings & Helpers

    private func textBinding(requestId: String, field: McpPanelField) -> Binding<String> {
        Binding(
            get: { coordinator.draftValue(for: requestId, field: field).textValue },
            set: { coordinator.setTextDraft($0, for: requestId, fieldId: field.id) }
        )
    }

    private func boolBinding(requestId: String, field: McpPanelField) -> Binding<Bool> {
        Binding(
            get: { coordinator.draftValue(for: requestId, field: field).boolValue },
            set: { coordinator.setBoolDraft($0, for: requestId, fieldId: field.id) }
        )
    }

    private func friendlyClientName(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty || trimmed == "unknown" || trimmed == "mcp-client" {
            return isEnglish ? "Local Assistant" : "本地助手"
        }
        let lower = trimmed.lowercased()
        if lower.contains("claude-code") || lower == "claude code" { return "Claude Code" }
        if lower.contains("claude") { return "Claude" }
        if lower.contains("codex") { return "Codex" }
        if lower.contains("cursor") { return "Cursor" }
        return trimmed
    }

    private func panelKindPresentation(_ kind: String) -> (label: String, color: Color) {
        switch kind {
        case "approval":
            return (isEnglish ? "Approval" : "审批确认", .orange)
        case "form":
            return (isEnglish ? "Parameters" : "参数输入", DesignTokens.Brand.pineAccent)
        case "decision":
            return (isEnglish ? "Decision" : "方案选择", DesignTokens.Brand.slateAccent)
        case "a2ui_panel":
            return (isEnglish ? "Card Panel" : "交互卡片", DesignTokens.Brand.pineAccent)
        default:
            return (isEnglish ? "Decision" : "人工确认", DesignTokens.Brand.pineAccent)
        }
    }

    private func toneColor(_ tone: McpPanelTone) -> Color {
        switch tone {
        case .neutral: return .primary
        case .positive: return .green
        case .warning: return .orange
        case .destructive: return .red
        }
    }

    private func numberRangeHint(min: Double?, max: Double?) -> String? {
        func fmt(_ v: Double) -> String {
            (v.isFinite && v.rounded() == v) ? String(Int64(v)) : String(v)
        }
        switch (min, max) {
        case let (lo?, hi?):
            return "\(fmt(lo))–\(fmt(hi))"
        case let (lo?, nil):
            return "≥ \(fmt(lo))"
        case let (nil, hi?):
            return "≤ \(fmt(hi))"
        case (nil, nil):
            return nil
        }
    }

    private var panelBackgroundColor: Color {
        DesignTokens.Brand.porcelainCanvas
    }

    private var cardBackgroundColor: Color {
        DesignTokens.Brand.cardSurface
    }

    private var hairlineBorderColor: Color {
        DesignTokens.Brand.hairlineBorder
    }
}
