import SwiftUI

/// Item 101: exhaustive node-level AI modify entry coverage for every `FlatNodeKind`.
///
/// The classification is a single exhaustive `switch`, so adding a new IR kind without
/// deciding its AI entry surface is a compile error. Three buckets:
///
/// - `selfAttached`: the primitive already owns its own node-level AI entry (Item 94/100):
///   context menu / header capsule / explicit fix button. These are never duplicated by
///   Item 101 module headers.
/// - `moduleHeader`: one of the 12 semantic visual/creative modules that receives a compact
///   module-header entry in Item 101. `livingScene` is one IR kind but covers two scene
///   scenarios (`live_vector` and `living_diorama`), both wired.
/// - `inheritedFromParent`: micro-controls and pure layout containers that must NOT get a new
///   node-level entry; modification is reached via the nearest section header or Point-to-Edit.
///   The root `page` is a pure layout container and falls in this bucket as well.
public enum HolmAiEntryCoverage: Sendable {
    public enum EntryKind: String, Sendable, Equatable {
        case selfAttached
        case moduleHeader
        case inheritedFromParent
    }

    /// Exhaustive classification of every `FlatNodeKind` case (39 at time of writing).
    public static func entryKind(for kind: FlatNodeKind) -> EntryKind {
        switch kind {
        // Existing self-attached primitives (13): section header, data displays with their
        // own AI attach, record row / error card explicit actions, and the seven Item 94/100
        // gesture-isolated creative/tactile primitives (creativeCanvas covers both sketches).
        case .section,
             .metricCard,
             .chart,
             .recordRow,
             .errorPlaceholder,
             .progressBar,
             .stampGrid,
             .imagePinboard,
             .compareSlider,
             .tactileDial,
             .visualPlot,
             .pebbleJar,
             .creativeCanvas:
            return .selfAttached

        // Item 101 + v1.2.0 + v1.3.0 semantic modules (18 kinds).
        case .livingScene,
             .heatmapGrid,
             .liveTimer,
             .timeline,
             .randomPicker,
             .mediaGallery,
             .filmstrip,
             .coverShelf,
             .kanbanBoard,
             .quadrantBoard,
             .form,
             .layoutFrame,
             .codeDiff,
             .logStream,
             .jsonTree,
             .artifactCanvas,
             .nodeGraph,
             .intervalTrack:
            return .moduleHeader

        // Micro-controls and pure layout containers (13 mandated kinds) plus the root page.
        case .page,
             .vStack,
             .hStack,
             .metricGrid,
             .list,
             .emptyState,
             .text,
             .actionChips,
             .chipItem,
             .button,
             .iconButton,
             .searchBar,
             .fieldInput,
             .segmentedControl:
            return .inheritedFromParent
        }
    }

    public static func isModuleHeader(_ kind: FlatNodeKind) -> Bool {
        entryKind(for: kind) == .moduleHeader
    }
}

/// Resolves the Item 101 module-header entry strategy from the shared deterministic policy.
/// Adds the selection-mode hiding rule on top of `sectionHeaderAiEntry` (the section policy keeps
/// the button mounted-but-disabled; Item 101 module headers hide it entirely in selection mode).
enum HolmAiModuleHeaderGate {
    static func entry(_ context: RenderContext?) -> HolmGestureIsolationPolicy.SectionHeaderAiEntry {
        guard let context else { return .none }
        return HolmGestureIsolationPolicy.sectionHeaderAiEntry(
            aiEditable: true,
            isPreviewMode: context.isPreviewMode,
            allowPointToEditInPreview: context.allowPointToEditInPreview,
            hasHandler: context.onRequestAiModify != nil
        )
    }

    static func showsInlineButton(_ context: RenderContext?) -> Bool {
        guard let context else { return false }
        return entry(context) == .inlineButton && !context.isSelectionMode
    }

    static func showsHoverCapsule(_ context: RenderContext?) -> Bool {
        entry(context) == .hoverCapsule
    }
}

/// Shared compact persistent AI 修改 button for every Item 101 module header.
///
/// Style/identifier match the canonical section header button (`holm.aiModify.headerInline`),
/// so VoiceOver and hosted tap harnesses see one consistent entry. The callback always carries
/// the exact `irNodeId` (never a render id) and a nil prompt.
struct HolmAiModuleInlineButton: View {
    let irNodeId: String
    let context: RenderContext

    var body: some View {
        if HolmAiModuleHeaderGate.showsInlineButton(context),
           let handler = context.onRequestAiModify {
            Button {
                guard !context.blocksBusinessInteraction else { return }
                handler(irNodeId, nil)
            } label: {
                Label("AI 修改", systemImage: "sparkles")
                    .font(.system(.caption, weight: .medium))
                    .foregroundStyle(context.accentColor)
                    // The header row can be width-constrained next to trailing controls
                    // (e.g. the heatmap range Picker); the entry must stay one compact line.
                    .lineLimit(1)
                    .fixedSize(horizontal: true, vertical: false)
            }
            .buttonStyle(.plain)
            .allowsHitTesting(!context.isSelectionMode)
            .accessibilityIdentifier("holm.aiModify.headerInline")
            .accessibilityLabel(
                Text(HolmKitL10n.isEnglish() ? "AI modify this module" : "用 AI 修改此模块")
            )
            .help(HolmKitL10n.isEnglish() ? "Refine this module with AI" : "用 AI 微调这个模块")
        }
    }
}

/// Compact header row for the six Item 101 modules that previously had no header
/// (`timeline`, `mediaGallery`, `coverShelf`, `kanbanBoard`, `form`, `layoutFrame`).
///
/// When `title` is nil/empty the row is an entry-only bar (the AI button is its sole content in
/// edit mode). It never wraps interactive content: callers place it as a sibling above the
/// scroll/canvas/input area. The whole bar carries the header-only AI modifier (context menu +
/// VoiceOver action + preview hover capsule) and the Item 100 avoidance markers.
struct HolmAiModuleHeaderBar: View {
    let title: String?
    let irNodeId: String?
    let context: RenderContext?
    var titleFont: Font = .subheadline.weight(.semibold)

    var body: some View {
        let trimmed = title?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        HStack(alignment: .firstTextBaseline, spacing: DesignTokens.Spacing.sm) {
            if !trimmed.isEmpty {
                Text(trimmed)
                    .font(titleFont)
                    .foregroundStyle(.primary)
                    .lineLimit(1)
                    .holmAiHeaderLeadingCluster()
            }
            Spacer(minLength: 4)
            if let irNodeId, let context {
                HolmAiModuleInlineButton(irNodeId: irNodeId, context: context)
                    .holmAiHeaderTrailingCluster()
            }
        }
        // Keep the bar hittable/measurable in preview even when the inline button is hidden.
        .frame(minHeight: 22)
        .contentShape(Rectangle())
        .holmAiModifiableHeaderOnly(
            irNodeId: irNodeId,
            context: context,
            showsHoverCapsule: HolmAiModuleHeaderGate.showsHoverCapsule(context)
        )
    }
}
