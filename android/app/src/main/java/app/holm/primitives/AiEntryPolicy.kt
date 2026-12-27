package app.holm.primitives

import uniffi.holm_ffi.FfiFlatNodeKind

/**
 * Item 101 — exhaustive node-level AI modify entry policy for the Android renderer.
 *
 * Mirrors the Apple `HolmAiEntryCoverage` classification one-for-one. Every one of the 39
 * [FfiFlatNodeKind] variants is classified into exactly one attachment bucket; the `when`
 * below is exhaustive over the sealed hierarchy, so adding a new IR kind without deciding its
 * AI entry surface is a compile error.
 *
 * - [AiEntryAttachment.SELF_ATTACHED]: the primitive already owns its node-level AI entry
 *   (Item 94/100: section header menu, record/error actions, the gesture-isolated creative
 *   and tactile primitives). Item 101 never duplicates these.
 * - [AiEntryAttachment.MODULE_HEADER]: one of the 12 semantic visual/creative modules that
 *   receives a compact header entry in Item 101. `livingScene` is one IR kind but covers two
 *   scenarios ([LivingSceneRoute.LIVE_VECTOR] and [LivingSceneRoute.LIVING_DIORAMA]), both
 *   wired to the same header wrapper.
 * - [AiEntryAttachment.INHERITED_FROM_PARENT]: micro-controls and pure layout containers
 *   that must NOT receive a new node-level entry; the nearest section header / Point-to-Edit
 *   remains the path. The root `page` is a pure layout container and lands here as well.
 *
 * The Android entry gesture is the existing [HolmHeaderAiFocusWrapper] (header-only long
 * press -> "Ask or edit" menu -> `ArenaCallbacks.onFocusNode` with the exact `irNodeId`).
 * No second gesture system is introduced.
 */
enum class AiEntryAttachment {
    SELF_ATTACHED,
    MODULE_HEADER,
    INHERITED_FROM_PARENT,
}

/** Route of the single [FfiFlatNodeKind.LivingScene] kind to its two rendered scenarios. */
enum class LivingSceneRoute {
    LIVE_VECTOR,
    LIVING_DIORAMA,
}

object AiEntryPolicy {
    /** Total number of `FfiFlatNodeKind` variants (IR v1.2 / v1.3.0). */
    const val KIND_COUNT: Int = 45

    const val SELF_ATTACHED_COUNT: Int = 13
    const val MODULE_HEADER_COUNT: Int = 18
    const val INHERITED_FROM_PARENT_COUNT: Int = 14

    /** Exhaustive classification of every [FfiFlatNodeKind] case. */
    fun attachment(kind: FfiFlatNodeKind): AiEntryAttachment = when (kind) {
        // Existing self-attached primitives (13).
        is FfiFlatNodeKind.Section,
        is FfiFlatNodeKind.MetricCard,
        is FfiFlatNodeKind.Chart,
        is FfiFlatNodeKind.RecordRow,
        is FfiFlatNodeKind.ErrorPlaceholder,
        is FfiFlatNodeKind.ProgressBar,
        is FfiFlatNodeKind.StampGrid,
        is FfiFlatNodeKind.ImagePinboard,
        is FfiFlatNodeKind.CompareSlider,
        is FfiFlatNodeKind.TactileDial,
        is FfiFlatNodeKind.VisualPlot,
        is FfiFlatNodeKind.PebbleJar,
        is FfiFlatNodeKind.CreativeCanvas,
        -> AiEntryAttachment.SELF_ATTACHED

        // Item 101 + v1.2.0 semantic modules (15 kinds; livingScene = live_vector + living_diorama).
        is FfiFlatNodeKind.LivingScene,
        is FfiFlatNodeKind.HeatmapGrid,
        is FfiFlatNodeKind.LiveTimer,
        is FfiFlatNodeKind.Timeline,
        is FfiFlatNodeKind.RandomPicker,
        is FfiFlatNodeKind.MediaGallery,
        is FfiFlatNodeKind.Filmstrip,
        is FfiFlatNodeKind.CoverShelf,
        is FfiFlatNodeKind.KanbanBoard,
        is FfiFlatNodeKind.QuadrantBoard,
        is FfiFlatNodeKind.Form,
        is FfiFlatNodeKind.LayoutFrame,
        is FfiFlatNodeKind.CodeDiff,
        is FfiFlatNodeKind.LogStream,
        is FfiFlatNodeKind.JsonTree,
        is FfiFlatNodeKind.ArtifactCanvas,
        is FfiFlatNodeKind.NodeGraph,
        is FfiFlatNodeKind.IntervalTrack,
        -> AiEntryAttachment.MODULE_HEADER

        // Micro-controls and pure layout containers (13 mandated kinds) plus the root page.
        is FfiFlatNodeKind.Page,
        is FfiFlatNodeKind.VStack,
        is FfiFlatNodeKind.HStack,
        is FfiFlatNodeKind.MetricGrid,
        is FfiFlatNodeKind.List,
        is FfiFlatNodeKind.EmptyState,
        is FfiFlatNodeKind.Text,
        is FfiFlatNodeKind.ActionChips,
        is FfiFlatNodeKind.ChipItem,
        is FfiFlatNodeKind.Button,
        is FfiFlatNodeKind.IconButton,
        is FfiFlatNodeKind.SearchBar,
        is FfiFlatNodeKind.FieldInput,
        is FfiFlatNodeKind.SegmentedControl,
        -> AiEntryAttachment.INHERITED_FROM_PARENT
    }

    fun isModuleHeader(kind: FfiFlatNodeKind): Boolean =
        attachment(kind) == AiEntryAttachment.MODULE_HEADER

    /**
     * Resolves the two `livingScene` render scenarios. The renderer uses the same rule:
     * explicit `living_diorama` scene kind or a present diorama state selects the diorama;
     * everything else (including `live_vector` / `liquid_cup`) renders the live vector.
     */
    fun livingSceneRoute(sceneKind: String?, hasDioramaState: Boolean): LivingSceneRoute =
        if (sceneKind?.equals("living_diorama", ignoreCase = true) == true || hasDioramaState) {
            LivingSceneRoute.LIVING_DIORAMA
        } else {
            LivingSceneRoute.LIVE_VECTOR
        }

    /**
     * Header label handed to `onFocusNode` together with the exact `irNodeId`. Prefer the
     * node's own title; fall back to a localized module name so headerless / untitled modules
     * still carry a useful label.
     */
    fun focusLabel(kind: FfiFlatNodeKind, title: String?, isChinese: Boolean): String {
        val trimmed = title?.trim()
        if (!trimmed.isNullOrEmpty()) return trimmed
        return defaultModuleLabel(kind, isChinese)
    }

    /** Localized fallback labels for the 12 module-header kinds. */
    fun defaultModuleLabel(kind: FfiFlatNodeKind, isChinese: Boolean): String = when (kind) {
        is FfiFlatNodeKind.LivingScene -> if (isChinese) "生活场景" else "Living scene"
        is FfiFlatNodeKind.HeatmapGrid -> if (isChinese) "日历热力图" else "Activity heatmap"
        is FfiFlatNodeKind.LiveTimer -> if (isChinese) "专注计时" else "Focus timer"
        is FfiFlatNodeKind.Timeline -> if (isChinese) "时间线" else "Timeline"
        is FfiFlatNodeKind.RandomPicker -> if (isChinese) "随机抽签" else "Random picker"
        is FfiFlatNodeKind.MediaGallery -> if (isChinese) "媒体画廊" else "Media gallery"
        is FfiFlatNodeKind.Filmstrip -> if (isChinese) "时间胶片" else "Filmstrip"
        is FfiFlatNodeKind.CoverShelf -> if (isChinese) "封面书架" else "Cover shelf"
        is FfiFlatNodeKind.KanbanBoard -> if (isChinese) "看板" else "Kanban board"
        is FfiFlatNodeKind.QuadrantBoard -> if (isChinese) "四象限" else "Quadrant board"
        is FfiFlatNodeKind.Form -> if (isChinese) "表单" else "Form"
        is FfiFlatNodeKind.LayoutFrame -> if (isChinese) "布局框架" else "Layout frame"
        is FfiFlatNodeKind.CodeDiff -> if (isChinese) "代码差异" else "Code diff"
        is FfiFlatNodeKind.LogStream -> if (isChinese) "日志流" else "Log stream"
        is FfiFlatNodeKind.JsonTree -> if (isChinese) "结构化树" else "JSON tree"
        is FfiFlatNodeKind.ArtifactCanvas -> if (isChinese) "视觉核验画布" else "Visual proof"
        is FfiFlatNodeKind.NodeGraph -> if (isChinese) "结构拓扑图" else "Topology"
        is FfiFlatNodeKind.IntervalTrack -> if (isChinese) "时间泳道轨" else "Timeline track"
        else -> if (isChinese) "模块" else "Module"
    }
}
