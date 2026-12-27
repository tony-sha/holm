package app.holm.primitives

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.horizontalScroll
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import kotlin.math.hypot
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.ErrorOutline
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.holm.R
import app.holm.agent.AgentPendingImage
import app.holm.agent.DecisionFollowupLogic
import app.holm.agent.SmartFormBarSummary
import app.holm.agent.SmartFormFillBar
import app.holm.agent.SmartFormFillProvider
import app.holm.core.SeedLocalizationOverlay
import app.holm.theme.LocalHolmTheme
import app.holm.ui.DirectLayoutBlockContainer
import app.holm.ui.DirectLayoutBlockInfoFactory
import app.holm.ui.DirectLayoutDualPlanner
import app.holm.ui.DirectLayoutEditorDefaults
import app.holm.ui.HolmReducedMotion
import app.holm.ui.LayoutPageMode
import app.holm.ui.rememberHolmReducedMotion
import kotlinx.coroutines.delay
import uniffi.holm_ffi.FfiActionBinding
import uniffi.holm_ffi.FfiButtonStyle
import uniffi.holm_ffi.FfiFieldType
import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiFlatResolvedNode
import uniffi.holm_ffi.FfiHolmValue
import uniffi.holm_ffi.FfiPickerStyle
import uniffi.holm_ffi.FfiResolvedArena
import uniffi.holm_ffi.FfiStackAlignment
import uniffi.holm_ffi.FfiTextStyle
import uniffi.holm_ffi.FfiTimerMode
import uniffi.holm_ffi.FfiTone
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Shared A7 gesture isolation contract for all 7 interactive/tactile primitives (Design v2 §2.7.3).
 *
 * Rules:
 * - Interactive primitives NEVER mount `combinedClickable` on their outer container or interactive canvas/cells.
 * - Local AI modification (`shape_node`) is strictly mounted on the primitive's header row via [HolmHeaderAiFocusWrapper].
 * - `Section` containing any interactive child NEVER mounts container-level long-press around children.
 */
object HolmInteractiveGestureIsolation {
    enum class AiModifyTarget {
        CONTAINER,
        HEADER_ONLY,
    }

    enum class InteractivePrimitiveKind {
        STAMP_GRID,
        PEBBLE_JAR,
        NATIVE_SKETCH,
        TACTILE_DIAL,
        COMPARE_SLIDER,
        IMAGE_PINBOARD,
        MOODBOARD,
        VISUAL_PLOT,
    }

    val ISOLATED_PRIMITIVES: Set<InteractivePrimitiveKind> = InteractivePrimitiveKind.entries.toSet()

    fun isolatesAncestorLongPress(kind: InteractivePrimitiveKind): Boolean = kind in ISOLATED_PRIMITIVES

    fun aiModifyTarget(hasInteractiveChild: Boolean): AiModifyTarget =
        if (hasInteractiveChild) AiModifyTarget.HEADER_ONLY else AiModifyTarget.CONTAINER

    /**
     * Cancels a `StampGrid` 0.45s hold charge as soon as pointer movement exceeds [touchSlopPx],
     * releasing vertical scrolling smoothly to parent `ScrollView` / `verticalScroll`.
     */
    fun shouldCancelStampHold(dxPx: Float, dyPx: Float, touchSlopPx: Float): Boolean =
        hypot(dxPx.toDouble(), dyPx.toDouble()) > touchSlopPx.toDouble()
}

/**
 * Header-only long-press AI focus wrapper (A7). Wraps ONLY a primitive's title/header row,
 * guaranteeing zero collision with interactive canvases, stamp cells, sliders, or dials.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun HolmHeaderAiFocusWrapper(
    onFocusHeader: (() -> Unit)?,
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    if (onFocusHeader == null) {
        Box(modifier = modifier) { content() }
        return
    }
    var menuOpen by remember { mutableStateOf(false) }
    val isZh = remember { Locale.getDefault().language.startsWith("zh") }
    Box(
        modifier = modifier.combinedClickable(
            onClick = {},
            onLongClick = { menuOpen = true },
        ),
    ) {
        content()
        DropdownMenu(
            expanded = menuOpen,
            onDismissRequest = { menuOpen = false },
        ) {
            DropdownMenuItem(
                text = { Text(if (isZh) "问/改此块" else "Ask or edit") },
                leadingIcon = { Icon(Icons.Outlined.AutoAwesome, contentDescription = null) },
                onClick = {
                    menuOpen = false
                    onFocusHeader()
                },
            )
        }
    }
}

/**
 * Item 101 compact module-header row for the 12 semantic modules.
 *
 * It is the Android counterpart of Apple's `HolmAiModuleHeaderBar`: a single title row that
 * carries the header-only [HolmHeaderAiFocusWrapper] entry (long-press -> "Ask or edit" ->
 * `onFocusNode` with the exact `irNodeId`). Callers place it as a sibling ABOVE scroll, canvas
 * and input areas; it never wraps interactive content. When [title] is blank the row still
 * occupies a compact one-line bar so the module stays reachable. Existing headers that already
 * own trailing controls keep their own Row and wrap it directly with
 * [HolmHeaderAiFocusWrapper] instead of using this helper.
 */
@Composable
fun HolmModuleAiHeaderRow(
    title: String,
    onFocusHeader: (() -> Unit)?,
    modifier: Modifier = Modifier,
    trailing: @Composable (() -> Unit)? = null,
) {
    val theme = LocalHolmTheme.current
    HolmHeaderAiFocusWrapper(
        onFocusHeader = onFocusHeader,
        modifier = modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(vertical = 2.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                text = title,
                style = MaterialTheme.typography.titleMedium,
                color = theme.textPrimary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            if (trailing != null) {
                trailing()
            }
        }
    }
}

data class ArenaCallbacks(
    val onAction: (binding: FfiActionBinding, formDraft: Map<String, FfiHolmValue>) -> Unit,
    val onStateChange: (stateKey: String, value: FfiHolmValue) -> Unit,
    val onFixInShaper: (suggestedPrompt: String) -> Unit = {},
    val thumbnailLoader: (String) -> androidx.compose.ui.graphics.ImageBitmap? = { null },
    val fullImageLoader: (String) -> androidx.compose.ui.graphics.ImageBitmap? = thumbnailLoader,
    val onFocusNode: ((nodeId: String, recordId: String?, label: String) -> Unit)? = null,
    val smartFormFillProvider: SmartFormFillProvider? = null,
    val islandId: String? = null,
    val onDecisionFollowupSelected: ((horizonDays: Int) -> Unit)? = null,
    val onFormSubmit: ((
        binding: FfiActionBinding,
        formDraft: Map<String, FfiHolmValue>,
        meta: app.holm.ui.FormSubmitMeta,
    ) -> Unit)? = null,
    val onReorderRecords: (
        entity: String,
        sortField: String,
        orderedRecordIds: List<String>,
        onRollback: () -> Unit,
    ) -> Unit = { _, _, _, _ -> },
    val draftStore: FormDraftStore? = null,
    val activeViewId: String = "home",
    val activeViewState: Map<String, FfiHolmValue> = emptyMap(),
    val lastErrorFormNodeId: String? = null,
)

/**
 * Editing scope carried through recursive [RenderNode] calls. Null in browse /
 * shaper-preview hosts, which keeps every top-level block chrome-free.
 */
val LocalDirectLayoutEditing =
    androidx.compose.runtime.compositionLocalOf<app.holm.ui.DirectLayoutEditingContext?> { null }

/**
 * Flat non-recursive renderer covering all 38 Holm IR primitives + ErrorPlaceholder.
 */
@Composable
fun ArenaRenderer(
    arena: FfiResolvedArena,
    callbacks: ArenaCallbacks,
    serverFieldErrors: Map<String, String> = emptyMap(),
    modifier: Modifier = Modifier,
    isEditingLayout: Boolean = false,
    isChinese: Boolean = true,
    onLayoutAction: ((app.holm.ui.DirectLayoutTweakAction) -> Unit)? = null,
    onLayoutGuardError: ((String) -> Unit)? = null,
) {
    val root = arena.nodes.getOrNull(arena.rootIndex.toInt()) ?: return
    val crossFilterState = remember(arena.rootIndex) { HolmCrossFilterState() }
    val effectiveDraftStore = callbacks.draftStore ?: remember(arena.rootIndex) { FormDraftStore() }
    val isEn = Locale.getDefault().language != "zh"
    val layoutContext = if (onLayoutAction != null && onLayoutGuardError != null) {
        app.holm.ui.DirectLayoutEditingContext(
            isEditing = isEditingLayout,
            isChinese = isChinese,
            onAction = onLayoutAction,
            onGuardError = onLayoutGuardError,
        )
    } else {
        null
    }
    androidx.compose.runtime.CompositionLocalProvider(
        LocalHolmCrossFilter provides crossFilterState,
        LocalFormDraftStore provides effectiveDraftStore,
        LocalDirectLayoutEditing provides layoutContext,
    ) {
        Column(modifier = modifier, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            HolmCrossFilterActiveBar(state = crossFilterState, isEnglish = isEn)
            RenderNode(
                nodes = arena.nodes,
                node = root,
                callbacks = callbacks,
                serverFieldErrors = serverFieldErrors,
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

/**
 * Renders one top-level Page child, mounting the direct-layout block overlay
 * when an editing context is provided. With no context (other hosts, tests) the
 * node is rendered verbatim with zero wrapper chrome.
 */
@Composable
private fun RenderPageTopLevelBlock(
    nodes: List<FfiFlatResolvedNode>,
    child: FfiFlatResolvedNode,
    index: Int,
    totalCount: Int,
    callbacks: ArenaCallbacks,
    serverFieldErrors: Map<String, String>,
    columnPlacementEnabled: Boolean,
    modifier: Modifier = Modifier,
) {
    val layoutContext = LocalDirectLayoutEditing.current
    if (layoutContext == null) {
        RenderNode(nodes, child, callbacks, serverFieldErrors, modifier)
        return
    }
    val info = remember(child.irNodeId, index, totalCount, layoutContext.isChinese) {
        DirectLayoutBlockInfoFactory.make(child, index, totalCount, layoutContext.isChinese)
    }
    DirectLayoutBlockContainer(
        isEditing = layoutContext.isEditing,
        block = info,
        isChinese = layoutContext.isChinese,
        onAction = layoutContext.onAction,
        onGuardError = layoutContext.onGuardError,
        columnPlacementEnabled = columnPlacementEnabled,
        modifier = modifier,
    ) {
        RenderNode(nodes, child, callbacks, serverFieldErrors, Modifier.fillMaxWidth())
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun RenderNode(
    nodes: List<FfiFlatResolvedNode>,
    node: FfiFlatResolvedNode,
    callbacks: ArenaCallbacks,
    serverFieldErrors: Map<String, String>,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    val children = remember(node.childrenIndices, nodes) {
        node.childrenIndices.mapNotNull { nodes.getOrNull(it.toInt()) }
    }

    when (val kind = node.kind) {
        is FfiFlatNodeKind.Page -> {
            val pageMode = LayoutPageMode.fromWire(kind.desktopLayout)
            // Android is mode-driven and has no archetype renderer: any
            // single_column page (including legacy weekend_handoff with an
            // archetype) is the plain stack; two_column/split use the dual
            // planner. This differs from Apple's legacy-archetype Default.
            val pageBranch = app.holm.ui.DirectLayoutPageBranch.resolve(
                mode = pageMode,
                hasArchetype = kind.archetype != null,
                layoutExplicit = kind.layoutExplicit,
            )
            val dualColumnAllowed =
                pageBranch != app.holm.ui.HolmPageRenderBranch.SINGLE_STACK
            val placementAllowed =
                app.holm.ui.DirectLayoutPageBranch.columnPlacementEnabled(pageBranch)
            Column(
                modifier = modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(theme.sectionSpacing),
            ) {
                if (!kind.subtitle.isNullOrBlank()) {
                    Text(
                        text = kind.subtitle,
                        style = MaterialTheme.typography.bodyMedium,
                        color = theme.textSecondary,
                    )
                }
                if (kind.toolbarIndices.isNotEmpty()) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .horizontalScroll(rememberScrollState()),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        kind.toolbarIndices.mapNotNull { nodes.getOrNull(it.toInt()) }.forEach { tb ->
                            RenderNode(nodes, tb, callbacks, serverFieldErrors)
                        }
                    }
                }
                if (dualColumnAllowed) {
                    BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
                        if (maxWidth >= DirectLayoutEditorDefaults.DUAL_COLUMN_MIN_WIDTH_DP.dp) {
                            // Wide dual/split page: order-preserving two-column rows.
                            val dualRows = remember(children) { DirectLayoutDualPlanner.plan(children) }
                            val indexById = remember(children) {
                                children.mapIndexed { i, n -> n.irNodeId to i }.toMap()
                            }
                            Column(
                                modifier = Modifier.fillMaxWidth(),
                                verticalArrangement = Arrangement.spacedBy(theme.sectionSpacing),
                            ) {
                                dualRows.forEach { row ->
                                    when (row) {
                                        is app.holm.ui.DirectLayoutDualRow.Full ->
                                            RenderPageTopLevelBlock(
                                                nodes = nodes,
                                                child = row.node,
                                                index = indexById[row.node.irNodeId] ?: 0,
                                                totalCount = children.size,
                                                callbacks = callbacks,
                                                serverFieldErrors = serverFieldErrors,
                                                columnPlacementEnabled = placementAllowed,
                                                modifier = Modifier.fillMaxWidth(),
                                            )
                                        is app.holm.ui.DirectLayoutDualRow.Pair -> Row(
                                            modifier = Modifier.fillMaxWidth(),
                                            horizontalArrangement = Arrangement.spacedBy(theme.sectionSpacing),
                                        ) {
                                            Box(modifier = Modifier.weight(1f)) {
                                                row.left?.let { leftNode ->
                                                    RenderPageTopLevelBlock(
                                                        nodes = nodes,
                                                        child = leftNode,
                                                        index = indexById[leftNode.irNodeId] ?: 0,
                                                        totalCount = children.size,
                                                        callbacks = callbacks,
                                                        serverFieldErrors = serverFieldErrors,
                                                        columnPlacementEnabled = placementAllowed,
                                                        modifier = Modifier.fillMaxWidth(),
                                                    )
                                                }
                                            }
                                            Box(modifier = Modifier.weight(1f)) {
                                                row.right?.let { rightNode ->
                                                    RenderPageTopLevelBlock(
                                                        nodes = nodes,
                                                        child = rightNode,
                                                        index = indexById[rightNode.irNodeId] ?: 0,
                                                        totalCount = children.size,
                                                        callbacks = callbacks,
                                                        serverFieldErrors = serverFieldErrors,
                                                        columnPlacementEnabled = placementAllowed,
                                                        modifier = Modifier.fillMaxWidth(),
                                                    )
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        } else {
                            // Narrow viewport: dual mode collapses to a stack.
                            children.forEachIndexed { index, child ->
                                RenderPageTopLevelBlock(
                                    nodes = nodes,
                                    child = child,
                                    index = index,
                                    totalCount = children.size,
                                    callbacks = callbacks,
                                    serverFieldErrors = serverFieldErrors,
                                    columnPlacementEnabled = placementAllowed,
                                    modifier = Modifier.fillMaxWidth(),
                                )
                            }
                        }
                    }
                } else {
                    children.forEachIndexed { index, child ->
                        RenderPageTopLevelBlock(
                            nodes = nodes,
                            child = child,
                            index = index,
                            totalCount = children.size,
                            callbacks = callbacks,
                            serverFieldErrors = serverFieldErrors,
                            columnPlacementEnabled = placementAllowed,
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                }
            }
        }

        is FfiFlatNodeKind.Section -> {
            // A7: Never mount container-level combinedClickable around children.
            // If Section has a title, mount header-only AI focus wrapper strictly on the title row.
            Column(
                modifier = modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (!kind.title.isNullOrBlank()) {
                    HolmHeaderAiFocusWrapper(
                        onFocusHeader = callbacks.onFocusNode?.let { fn ->
                            { fn(node.irNodeId, null, kind.title) }
                        },
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            Text(
                                text = kind.title,
                                style = MaterialTheme.typography.titleMedium,
                                color = theme.textPrimary,
                                fontWeight = FontWeight.SemiBold,
                            )
                            if (!kind.subtitle.isNullOrBlank()) {
                                Text(
                                    text = kind.subtitle,
                                    style = MaterialTheme.typography.labelSmall,
                                    color = theme.textSecondary,
                                )
                            }
                        }
                    }
                }
                children.forEach { child ->
                    RenderNode(nodes, child, callbacks, serverFieldErrors)
                }
            }
        }

        is FfiFlatNodeKind.VStack -> {
            val hAlign = when (kind.alignment) {
                FfiStackAlignment.CENTER -> Alignment.CenterHorizontally
                FfiStackAlignment.TRAILING -> Alignment.End
                else -> Alignment.Start
            }
            Column(
                modifier = modifier.fillMaxWidth(),
                horizontalAlignment = hAlign,
                verticalArrangement = Arrangement.spacedBy((kind.spacing ?: 8u).toInt().dp),
            ) {
                children.forEach { child ->
                    RenderNode(nodes, child, callbacks, serverFieldErrors)
                }
            }
        }

        is FfiFlatNodeKind.HStack -> {
            val vAlign = when (kind.alignment) {
                FfiStackAlignment.TOP -> Alignment.Top
                FfiStackAlignment.BOTTOM -> Alignment.Bottom
                else -> Alignment.CenterVertically
            }
            // Item114 P1: the compat projection's record action row
            // (check-in/delete) is a direct child of the padding-less List
            // card, while RecordRow pads its own content by cardPadding.
            // Align the buttons with the row text and lift them off the
            // card's bottom border. Scoped to the projection's stable id
            // prefix so generic HStack layout (seed month switchers, etc.)
            // is completely untouched.
            val item114ActionRow = node.irNodeId.startsWith("it114_actions_")
            Row(
                modifier = modifier
                    .fillMaxWidth()
                    // Tag before the inset padding so the semantics bounds
                    // describe the whole row (including the bottom inset).
                    .then(
                        if (item114ActionRow) Modifier.testTag("item114_actions_row") else Modifier,
                    )
                    .then(
                        if (item114ActionRow) {
                            Modifier
                                .padding(
                                    start = theme.cardPadding,
                                    end = theme.cardPadding,
                                    bottom = 10.dp,
                                )
                        } else {
                            Modifier
                        },
                    ),
                verticalAlignment = vAlign,
                horizontalArrangement = Arrangement.spacedBy((kind.spacing ?: 8u).toInt().dp),
            ) {
                children.forEach { child ->
                    RenderNode(nodes, child, callbacks, serverFieldErrors, modifier = Modifier.weight(1f))
                }
            }
        }

        is FfiFlatNodeKind.MetricGrid -> {
            val cols = (kind.columns?.toInt() ?: 2).coerceIn(1, 3)
            Column(
                modifier = modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                children.chunked(cols).forEach { rowItems ->
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        rowItems.forEach { child ->
                            RenderNode(nodes, child, callbacks, serverFieldErrors, modifier = Modifier.weight(1f))
                        }
                        repeat(cols - rowItems.size) {
                            Spacer(Modifier.weight(1f))
                        }
                    }
                }
            }
        }

        is FfiFlatNodeKind.MetricCard -> {
            val shape = RoundedCornerShape(theme.cornerRadius)
            val valColor = toneToColor(kind.tone, theme.textPrimary, theme.accent, theme.positive, theme.warning, theme.danger)
            var focusMenuOpen by remember(node.renderId) { mutableStateOf(false) }
            Box(
                modifier = modifier
                    .fillMaxWidth()
                    .clip(shape)
                    .background(theme.bgCard)
                    .border(theme.borderWidth, theme.border, shape)
                    .then(
                        if (callbacks.onFocusNode != null) {
                            Modifier.combinedClickable(
                                onClick = {},
                                onLongClick = { focusMenuOpen = true },
                            )
                        } else {
                            Modifier
                        },
                    )
                    .padding(theme.cardPadding),
            ) {
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(
                        text = kind.label,
                        style = MaterialTheme.typography.labelSmall,
                        color = theme.textSecondary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = kind.value,
                        style = MaterialTheme.typography.headlineMedium,
                        color = valColor,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (!kind.subtitle.isNullOrBlank()) {
                        Text(
                            text = kind.subtitle,
                            style = MaterialTheme.typography.labelSmall,
                            color = theme.textSecondary,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                if (callbacks.onFocusNode != null) {
                    DropdownMenu(
                        expanded = focusMenuOpen,
                        onDismissRequest = { focusMenuOpen = false },
                    ) {
                        DropdownMenuItem(
                            text = { Text(if (Locale.getDefault().language.startsWith("zh")) "问/改此块" else "Ask or edit") },
                            leadingIcon = { Icon(Icons.Outlined.AutoAwesome, contentDescription = null) },
                            onClick = {
                                focusMenuOpen = false
                                callbacks.onFocusNode.invoke(node.irNodeId, null, kind.label)
                            },
                        )
                    }
                }
            }
        }

        is FfiFlatNodeKind.Chart -> {
            var focusMenuOpen by remember(node.renderId) { mutableStateOf(false) }
            Box(
                modifier = modifier
                    .fillMaxWidth()
                    .then(
                        if (callbacks.onFocusNode != null) {
                            Modifier.combinedClickable(
                                onClick = {},
                                onLongClick = { focusMenuOpen = true },
                            )
                        } else {
                            Modifier
                        },
                    ),
            ) {
                HolmChartCard(
                    chartType = kind.chartType,
                    title = kind.title,
                    yLabel = kind.yLabel,
                    thresholdLine = kind.thresholdLine,
                    tone = kind.tone,
                    points = kind.points,
                    modifier = Modifier.fillMaxWidth(),
                )
                if (callbacks.onFocusNode != null) {
                    DropdownMenu(
                        expanded = focusMenuOpen,
                        onDismissRequest = { focusMenuOpen = false },
                    ) {
                        DropdownMenuItem(
                            text = { Text(if (Locale.getDefault().language.startsWith("zh")) "问/改此块" else "Ask or edit") },
                            leadingIcon = { Icon(Icons.Outlined.AutoAwesome, contentDescription = null) },
                            onClick = {
                                focusMenuOpen = false
                                callbacks.onFocusNode.invoke(node.irNodeId, null, kind.title.orEmpty())
                            },
                        )
                    }
                }
            }
        }

        is FfiFlatNodeKind.List -> {
            val singleEmptyChild = if (kind.isEmpty && children.size == 1) children.first() else null
            val emptyChildKind = singleEmptyChild?.kind as? FfiFlatNodeKind.EmptyState
            if (singleEmptyChild != null &&
                emptyChildKind != null &&
                HolmListReorderHelper.shouldShowPromptStarter(emptyChildKind, kind.unfilteredTotalCount)
            ) {
                androidx.compose.runtime.CompositionLocalProvider(
                    LocalParentListUnfilteredCount provides kind.unfilteredTotalCount,
                ) {
                    HolmPromptStarter(
                        node = singleEmptyChild,
                        kind = emptyChildKind,
                        callbacks = callbacks,
                        modifier = modifier,
                    )
                }
            } else {
                val crossFilter = LocalHolmCrossFilter.current
                val hasActiveCrossFilter = crossFilter?.activeEntries()?.isNotEmpty() == true
                val hasActiveSearch = remember(nodes, callbacks.activeViewState, callbacks.islandId) {
                    HolmListReorderHelper.hasActiveSearchInArenaOrState(
                        nodes = nodes,
                        viewState = callbacks.activeViewState,
                        islandId = callbacks.islandId,
                    )
                }
                val canReorder = HolmListReorderHelper.isReorderEnabled(
                    listKind = kind,
                    childCount = children.size,
                    hasActiveCrossFilter = hasActiveCrossFilter,
                    hasActiveSearch = hasActiveSearch,
                )
                androidx.compose.runtime.CompositionLocalProvider(
                    LocalParentListUnfilteredCount provides kind.unfilteredTotalCount,
                ) {
                    HolmSortableList(
                        node = node,
                        kind = kind,
                        children = children,
                        canReorder = canReorder,
                        callbacks = callbacks,
                        renderRowChild = { child ->
                            RenderNode(nodes, child, callbacks, serverFieldErrors)
                        },
                        modifier = modifier,
                    )
                }
            }
        }

        is FfiFlatNodeKind.RecordRow -> {
            val badgeColor = toneToColor(kind.tone, theme.textSecondary, theme.accent, theme.positive, theme.warning, theme.danger)
            var focusMenuOpen by remember(node.renderId) { mutableStateOf(false) }
            val recordId = (kind.onTap?.params?.get("record_id") as? FfiHolmValue.Text)?.value
            Box(modifier = modifier.fillMaxWidth()) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .then(
                            if (callbacks.onFocusNode != null) {
                                Modifier.combinedClickable(
                                    onClick = { kind.onTap?.let { callbacks.onAction(it, emptyMap()) } },
                                    onLongClick = { focusMenuOpen = true },
                                )
                            } else if (kind.onTap != null) {
                                Modifier.clickable { callbacks.onAction(kind.onTap, emptyMap()) }
                            } else {
                                Modifier
                            },
                        )
                        .padding(horizontal = theme.cardPadding, vertical = 10.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Column(
                        modifier = Modifier
                            .weight(1f)
                            // Item114 P1: exposes the real text-column width for
                            // the layout regression (Robolectric ships no CJK
                            // font metrics, so width must be asserted via the
                            // measured constraint, not glyph bounds).
                            .testTag("item114_record_title_column"),
                        verticalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        Text(
                            text = kind.title,
                            style = MaterialTheme.typography.bodyLarge,
                            color = theme.textPrimary,
                            fontWeight = FontWeight.Medium,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        if (!kind.subtitle.isNullOrBlank()) {
                            Text(
                                text = kind.subtitle,
                                style = MaterialTheme.typography.labelSmall,
                                color = theme.textSecondary,
                                // Item114 P1 (B-CARD-01): localized record
                                // subtitles pack location + scale + status
                                // ("日本京都 · 想去程度 5/5 · 未打卡"). Allow
                                // two lines so narrow text columns never clip
                                // the check-in status behind an ellipsis; the
                                // projected cluster gives the row full width
                                // on 360dp phones, so this is only a safety net.
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        if (!kind.badge.isNullOrBlank()) {
                            Box(
                                modifier = Modifier
                                    .clip(RoundedCornerShape(6.dp))
                                    .background(badgeColor.copy(alpha = 0.14f))
                                    .padding(horizontal = 6.dp, vertical = 2.dp),
                            ) {
                                Text(
                                    text = kind.badge,
                                    style = MaterialTheme.typography.labelSmall,
                                    color = badgeColor,
                                )
                            }
                        }
                        if (!kind.trailing.isNullOrBlank()) {
                            Text(
                                text = kind.trailing,
                                style = MaterialTheme.typography.bodyMedium,
                                color = theme.textPrimary,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                    }
                }
                if (kind.progress != null) {
                    LinearProgressIndicator(
                        progress = { kind.progress.toFloat().coerceIn(0f, 1f) },
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(5.dp)
                            .clip(RoundedCornerShape(99.dp)),
                        color = badgeColor,
                        trackColor = theme.border.copy(alpha = 0.35f),
                    )
                }
            }
                if (callbacks.onFocusNode != null) {
                    DropdownMenu(
                        expanded = focusMenuOpen,
                        onDismissRequest = { focusMenuOpen = false },
                    ) {
                        DropdownMenuItem(
                            text = { Text(if (Locale.getDefault().language.startsWith("zh")) "问/改此块" else "Ask or edit") },
                            leadingIcon = { Icon(Icons.Outlined.AutoAwesome, contentDescription = null) },
                            onClick = {
                                focusMenuOpen = false
                                callbacks.onFocusNode.invoke(node.irNodeId, recordId, kind.title)
                            },
                        )
                    }
                }
            }
        }

        is FfiFlatNodeKind.EmptyState -> {
            val parentUnfilteredCount = LocalParentListUnfilteredCount.current
            if (HolmListReorderHelper.shouldShowPromptStarter(kind, parentUnfilteredCount)) {
                HolmPromptStarter(
                    node = node,
                    kind = kind,
                    callbacks = callbacks,
                    modifier = modifier,
                )
            } else {
                Column(
                    modifier = modifier
                        .fillMaxWidth()
                        .padding(vertical = 28.dp, horizontal = 16.dp)
                        .testTag("empty_state_standard_${node.irNodeId}"),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(
                        imageVector = IconMapper.fromSymbolName(kind.icon),
                        contentDescription = null,
                        tint = theme.textSecondary,
                        modifier = Modifier.size(34.dp),
                    )
                    Text(
                        text = kind.title,
                        style = MaterialTheme.typography.titleMedium,
                        color = theme.textPrimary,
                    )
                    if (!kind.subtitle.isNullOrBlank()) {
                        Text(
                            text = kind.subtitle,
                            style = MaterialTheme.typography.bodyMedium,
                            color = theme.textSecondary,
                        )
                    }
                    if (kind.action != null && !kind.actionLabel.isNullOrBlank()) {
                        Spacer(Modifier.height(4.dp))
                        Button(onClick = { callbacks.onAction(kind.action, emptyMap()) }) {
                            Text(kind.actionLabel)
                        }
                    }
                }
            }
        }

        is FfiFlatNodeKind.Text -> {
            val style = when (kind.style) {
                FfiTextStyle.HEADLINE -> MaterialTheme.typography.titleLarge
                FfiTextStyle.SUBHEADLINE -> MaterialTheme.typography.titleMedium
                FfiTextStyle.CAPTION -> MaterialTheme.typography.labelSmall
                FfiTextStyle.MONOSPACE -> MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace)
                else -> MaterialTheme.typography.bodyLarge
            }
            val color = toneToColor(kind.tone, theme.textPrimary, theme.accent, theme.positive, theme.warning, theme.danger)
            Text(
                text = kind.content,
                style = style,
                color = color,
                modifier = modifier,
            )
        }

        is FfiFlatNodeKind.ActionChips -> {
            HolmQuickActionBar(
                nodes = nodes,
                node = node,
                kind = kind,
                chipChildren = children,
                callbacks = callbacks,
                serverFieldErrors = serverFieldErrors,
                renderChild = { child ->
                    RenderNode(nodes, child, callbacks, serverFieldErrors)
                },
                modifier = modifier,
            )
        }

        is FfiFlatNodeKind.ChipItem -> {
            FilterChip(
                selected = kind.active,
                onClick = { callbacks.onAction(kind.action, emptyMap()) },
                label = { Text(kind.label, maxLines = 1) },
                leadingIcon = if (!kind.icon.isNullOrBlank()) {
                    {
                        Icon(
                            imageVector = IconMapper.fromSymbolName(kind.icon),
                            contentDescription = null,
                            modifier = Modifier.size(16.dp),
                        )
                    }
                } else null,
            )
        }

        is FfiFlatNodeKind.Button -> {
            val click = { callbacks.onAction(kind.action, emptyMap()) }
            when (kind.style) {
                FfiButtonStyle.SECONDARY -> OutlinedButton(onClick = click, enabled = !kind.disabled, modifier = modifier) {
                    ButtonLabelContent(kind.icon, kind.label)
                }
                FfiButtonStyle.DESTRUCTIVE -> Button(
                    onClick = click,
                    enabled = !kind.disabled,
                    colors = ButtonDefaults.buttonColors(containerColor = theme.danger, contentColor = Color.White),
                    modifier = modifier,
                ) {
                    ButtonLabelContent(kind.icon, kind.label)
                }
                FfiButtonStyle.PLAIN -> TextButton(onClick = click, enabled = !kind.disabled, modifier = modifier) {
                    ButtonLabelContent(kind.icon, kind.label)
                }
                else -> Button(onClick = click, enabled = !kind.disabled, modifier = modifier) {
                    ButtonLabelContent(kind.icon, kind.label)
                }
            }
        }

        is FfiFlatNodeKind.IconButton -> {
            OutlinedButton(
                onClick = { callbacks.onAction(kind.action, emptyMap()) },
                enabled = !kind.disabled,
            ) {
                Icon(
                    imageVector = IconMapper.fromSymbolName(kind.icon),
                    contentDescription = kind.label,
                    modifier = Modifier.size(16.dp),
                )
                Spacer(Modifier.width(4.dp))
                Text(kind.label, maxLines = 1)
            }
        }

        is FfiFlatNodeKind.SearchBar -> {
            var localText by remember(kind.stateKey, kind.currentValue) { mutableStateOf(kind.currentValue) }
            OutlinedTextField(
                value = localText,
                onValueChange = {
                    localText = it
                    val mapped = callbacks.islandId?.let { id ->
                        SeedLocalizationOverlay.mapSearchQueryForSeed(id, it)
                    } ?: it
                    callbacks.onStateChange(kind.stateKey, FfiHolmValue.Text(mapped))
                },
                leadingIcon = {
                    Icon(Icons.Outlined.Search, contentDescription = null)
                },
                placeholder = {
                    Text(kind.placeholder ?: "")
                },
                singleLine = true,
                shape = RoundedCornerShape(theme.cornerRadius),
                modifier = modifier.fillMaxWidth(),
            )
        }

        is FfiFlatNodeKind.ProgressBar -> {
            val shape = RoundedCornerShape(theme.cornerRadius)
            val barColor = toneToColor(kind.tone, theme.accent, theme.accent, theme.positive, theme.warning, theme.danger)
            Box(
                modifier = modifier
                    .fillMaxWidth()
                    .clip(shape)
                    .background(theme.bgCard)
                    .border(theme.borderWidth, theme.border, shape)
                    .padding(theme.cardPadding),
            ) {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(
                            text = kind.label.orEmpty(),
                            style = MaterialTheme.typography.bodyMedium,
                            color = theme.textPrimary,
                            fontWeight = FontWeight.Medium,
                        )
                        if (kind.showPercentage) {
                            Text(
                                text = "${(kind.ratio * 100.0).toInt()}%",
                                style = MaterialTheme.typography.labelSmall,
                                color = barColor,
                                fontWeight = FontWeight.Bold,
                            )
                        }
                    }
                    LinearProgressIndicator(
                        progress = { kind.ratio.toFloat().coerceIn(0f, 1f) },
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(8.dp)
                            .clip(RoundedCornerShape(99.dp)),
                        color = barColor,
                        trackColor = theme.border.copy(alpha = 0.35f),
                    )
                    if (!kind.subtitle.isNullOrBlank()) {
                        Text(
                            text = kind.subtitle,
                            style = MaterialTheme.typography.labelSmall,
                            color = theme.textSecondary,
                        )
                    }
                }
            }
        }

        is FfiFlatNodeKind.SegmentedControl -> {
            Column(
                modifier = modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                if (!kind.label.isNullOrBlank()) {
                    Text(kind.label, style = MaterialTheme.typography.labelSmall, color = theme.textSecondary)
                }
                SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                    kind.options.forEachIndexed { idx, opt ->
                        SegmentedButton(
                            shape = SegmentedButtonDefaults.itemShape(index = idx, count = kind.options.size),
                            selected = kind.currentValue == opt.value,
                            onClick = { callbacks.onStateChange(kind.stateKey, FfiHolmValue.Text(opt.value)) },
                            label = { Text(opt.label, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        )
                    }
                }
            }
        }

        is FfiFlatNodeKind.Form -> {
            val isZh = remember { Locale.getDefault().language.startsWith("zh") }
            val onFocusHeader = callbacks.onFocusNode?.let { fn ->
                { fn(node.irNodeId, null, AiEntryPolicy.focusLabel(kind, null, isZh)) }
            }
            HolmFormRouter(
                nodes = nodes,
                node = node,
                kind = kind,
                children = children,
                callbacks = callbacks,
                serverFieldErrors = serverFieldErrors,
                onFocusHeader = onFocusHeader,
                compactHeader = {
                    HolmModuleAiHeaderRow(
                        title = AiEntryPolicy.focusLabel(kind, null, isZh),
                        onFocusHeader = onFocusHeader,
                    )
                },
                renderFallbackNode = { child ->
                    RenderNode(nodes, child, callbacks, serverFieldErrors)
                },
                modifier = modifier,
            )
        }

        is FfiFlatNodeKind.FieldInput -> {
            // Normally rendered inside Form; standalone fallback avoids silent drop.
            HolmFormFieldInputRow(
                spec = kind,
                value = null,
                error = serverFieldErrors[node.irNodeId] ?: serverFieldErrors[kind.field],
                onValueChange = {},
                islandId = callbacks.islandId,
            )
        }

        is FfiFlatNodeKind.HeatmapGrid -> {
            val isEn = Locale.getDefault().language != "zh"
            HolmHeatmapGrid(
                title = kind.title,
                defaultDays = kind.days.toInt(),
                cells = kind.cells.map {
                    HeatmapCellModel(
                        dateIso = it.dateIso,
                        count = it.count.toInt(),
                        value = it.value,
                        level = it.level.toInt(),
                    )
                },
                modifier = modifier,
                isEnglish = isEn,
                onDayTap = kind.onDayTap?.let { binding ->
                    { cell ->
                        val params = binding.params + ("date" to FfiHolmValue.Text(cell.dateIso))
                        callbacks.onAction(FfiActionBinding(binding.action, params, binding.confirm), emptyMap())
                    }
                },
                onFocusHeader = callbacks.onFocusNode?.let { fn ->
                    { fn(node.irNodeId, null, AiEntryPolicy.focusLabel(kind, kind.title, !isEn)) }
                },
            )
        }

        is FfiFlatNodeKind.LiveTimer -> {
            val isEn = Locale.getDefault().language != "zh"
            HolmLiveTimer(
                title = kind.title,
                mode = if (kind.mode == FfiTimerMode.STOPWATCH) HolmTimerMode.STOPWATCH else HolmTimerMode.COUNTDOWN,
                defaultSeconds = kind.defaultSeconds.toInt(),
                presetSeconds = kind.presetSeconds.map { it.toInt() },
                tone = kind.tone?.name?.lowercase() ?: "accent",
                modifier = modifier,
                isEnglish = isEn,
                onComplete = kind.onComplete?.let { binding ->
                    { elapsedSeconds ->
                        val params = binding.params + ("elapsed_seconds" to FfiHolmValue.Int(elapsedSeconds.toLong()))
                        callbacks.onAction(FfiActionBinding(binding.action, params, binding.confirm), emptyMap())
                    }
                },
                onFocusHeader = callbacks.onFocusNode?.let { fn ->
                    { fn(node.irNodeId, null, AiEntryPolicy.focusLabel(kind, kind.title, !isEn)) }
                },
            )
        }

        is FfiFlatNodeKind.Timeline -> {
            val isEn = Locale.getDefault().language != "zh"
            HolmTimeline(
                title = kind.title,
                entries = kind.entries.map {
                    TimelineEntryModel(
                        recordId = it.recordId,
                        dateLabel = it.dateLabel,
                        title = it.title,
                        subtitle = it.subtitle,
                        badge = it.badge,
                        attachmentId = it.attachmentId,
                    )
                },
                tone = kind.tone?.name?.lowercase() ?: "neutral",
                modifier = modifier,
                isEnglish = isEn,
                thumbnailLoader = callbacks.thumbnailLoader,
                onFocusHeader = callbacks.onFocusNode?.let { fn ->
                    { fn(node.irNodeId, null, AiEntryPolicy.focusLabel(kind, kind.title, !isEn)) }
                },
            )
        }

        is FfiFlatNodeKind.CoverShelf -> {
            val isEn = Locale.getDefault().language != "zh"
            HolmCoverShelf(
                items = kind.items.map {
                    CoverItemModel(
                        recordId = it.recordId,
                        title = it.title,
                        subtitle = it.subtitle,
                        coverAttachmentId = it.coverAttachmentId,
                        coverSeed = it.coverSeed,
                        badge = it.badge,
                        progress = it.progress,
                    )
                },
                modifier = modifier,
                columns = kind.columns.toInt(),
                isEnglish = isEn,
                title = kind.title,
                onFocusHeader = callbacks.onFocusNode?.let { fn ->
                    { fn(node.irNodeId, null, AiEntryPolicy.focusLabel(kind, kind.title, !isEn)) }
                },
                coverBitmapLoader = callbacks.thumbnailLoader,
                onItemClick = { item ->
                    val binding = kind.items.firstOrNull { it.recordId == item.recordId }?.onTap
                    if (binding != null) {
                        callbacks.onAction(binding, emptyMap())
                    }
                },
            )
        }

        is FfiFlatNodeKind.KanbanBoard -> {
            val isEn = Locale.getDefault().language != "zh"
            HolmKanbanBoard(
                columns = kind.columns.map {
                    KanbanColumnModel(
                        key = it.key,
                        label = it.label,
                        count = it.count.toInt(),
                    )
                },
                items = kind.items.map {
                    KanbanItemModel(
                        columnKey = it.columnKey,
                        recordId = it.recordId,
                        title = it.title,
                        subtitle = it.subtitle,
                        trailing = it.trailing,
                    )
                },
                modifier = modifier,
                isEnglish = isEn,
                onFocusHeader = callbacks.onFocusNode?.let { fn ->
                    { fn(node.irNodeId, null, AiEntryPolicy.focusLabel(kind, null, !isEn)) }
                },
                onMoveItem = { recordId, targetGroup ->
                    val params = kind.onMove.params.toMutableMap().apply {
                        put("record_id", FfiHolmValue.Text(recordId))
                        put("target_group", FfiHolmValue.Text(targetGroup))
                        put("to_group", FfiHolmValue.Text(targetGroup))
                        val field = kind.groupField.trim()
                        if (field.isNotEmpty()) {
                            put(field, FfiHolmValue.Text(targetGroup))
                        }
                    }
                    callbacks.onAction(
                        FfiActionBinding(kind.onMove.action, params, kind.onMove.confirm),
                        emptyMap(),
                    )
                },
                onItemClick = { item ->
                    val binding = kind.items.firstOrNull { it.recordId == item.recordId }?.onTap
                    if (binding != null) {
                        callbacks.onAction(binding, emptyMap())
                    }
                },
            )
        }

        is FfiFlatNodeKind.QuadrantBoard -> {
            val isEn = Locale.getDefault().language != "zh"
            HolmQuadrantBoard(
                label = kind.label,
                points = kind.points.map {
                    QuadrantPointModel(
                        recordId = it.recordId,
                        label = it.label,
                        xNorm = it.xNorm,
                        yNorm = it.yNorm,
                        rawX = it.rawX,
                        rawY = it.rawY,
                    )
                },
                modifier = modifier,
                quadrantLabels = kind.quadrantLabels,
                isEnglish = isEn,
                crossFilterChannel = node.irNodeId.ifBlank { "quadrant" },
                onFocusHeader = callbacks.onFocusNode?.let { fn ->
                    { fn(node.irNodeId, null, AiEntryPolicy.focusLabel(kind, kind.label, !isEn)) }
                },
                onPointClick = { pt ->
                    val binding = kind.points.firstOrNull { it.recordId == pt.recordId }?.onTap
                    if (binding != null) {
                        callbacks.onAction(binding, emptyMap())
                    }
                },
            )
        }

        is FfiFlatNodeKind.StampGrid -> {
            val stampFocusFallback = stringResource(R.string.stamp_grid_title_default)
            HolmStampGrid(
                model = StampGridModel(
                    title = kind.title,
                    islandId = callbacks.islandId,
                    targetCount = kind.targetCount.toInt(),
                    currentStreak = kind.currentStreak.toInt(),
                    longestStreak = kind.longestStreak.toInt(),
                    stampIcon = kind.stampIcon,
                    tone = kind.tone?.name?.lowercase(),
                    cells = kind.cells.map {
                        StampCellModel(
                            dateIso = it.dateIso,
                            stamped = it.stamped,
                            label = it.label,
                        )
                    },
                ),
                onStamp = { cell ->
                    val binding = kind.onStamp
                    if (binding != null) {
                        val params = binding.params + ("date" to FfiHolmValue.Text(cell.dateIso))
                        callbacks.onAction(FfiActionBinding(binding.action, params, binding.confirm), emptyMap())
                    }
                },
                onFocusHeader = callbacks.onFocusNode?.let { fn ->
                    { fn(node.irNodeId, null, kind.title ?: stampFocusFallback) }
                },
                modifier = modifier,
            )
        }

        is FfiFlatNodeKind.RandomPicker -> {
            val isChinese = Locale.getDefault().language.startsWith("zh")
            HolmRandomPicker(
                model = RandomPickerModel(
                    title = kind.title,
                    buttonLabel = kind.buttonLabel,
                    style = if (kind.style == FfiPickerStyle.BLIND_BOX) PickerStyleKind.BLIND_BOX else PickerStyleKind.WHEEL,
                    tone = kind.tone?.name?.lowercase(),
                    candidates = kind.candidates.map {
                        PickerCandidateModel(id = it.id, label = it.label, value = it.value)
                    },
                ),
                onPick = kind.onPick?.let { binding ->
                    { candidate ->
                        val params = binding.params + mapOf(
                            "choice" to FfiHolmValue.Text(candidate.value),
                            "choice_label" to FfiHolmValue.Text(candidate.label),
                        )
                        callbacks.onAction(FfiActionBinding(binding.action, params, binding.confirm), emptyMap())
                    }
                },
                modifier = modifier,
                onFocusHeader = callbacks.onFocusNode?.let { fn ->
                    { fn(node.irNodeId, null, AiEntryPolicy.focusLabel(kind, kind.title, isChinese)) }
                },
            )
        }

        is FfiFlatNodeKind.MediaGallery -> {
            val isChinese = Locale.getDefault().language.startsWith("zh")
            val galleryLabel = AiEntryPolicy.focusLabel(kind, null, isChinese)
            HolmMediaGallery(
                title = galleryLabel,
                model = MediaGalleryModel(
                    columns = kind.columns.toInt(),
                    items = kind.items.map {
                        MediaGalleryItemModel(
                            recordId = it.recordId,
                            attachmentId = it.attachmentId,
                            caption = it.caption,
                            dateLabel = it.dateLabel,
                            hasThumb = it.hasThumb,
                        )
                    },
                ),
                onTapItem = { item ->
                    val binding = kind.items.firstOrNull { it.recordId == item.recordId }?.onTap
                    if (binding != null) {
                        callbacks.onAction(binding, emptyMap())
                    }
                },
                thumbnailLoader = callbacks.thumbnailLoader,
                fullImageLoader = callbacks.fullImageLoader,
                onAddPhoto = kind.onAdd?.let { binding ->
                    { callbacks.onAction(binding, emptyMap()) }
                },
                modifier = modifier,
                onFocusHeader = callbacks.onFocusNode?.let { fn ->
                    { fn(node.irNodeId, null, galleryLabel) }
                },
            )
        }

        is FfiFlatNodeKind.ImagePinboard -> {
            val bitmapProvider: (String) -> android.graphics.Bitmap? = { id ->
                (callbacks.fullImageLoader(id) ?: callbacks.thumbnailLoader(id))?.asAndroidBitmap()
            }
            HolmImagePinboard(
                model = ImagePinboardModel(
                    title = kind.title,
                    baseAttachmentId = kind.baseAttachmentId,
                    pins = kind.pins.map { pin ->
                        PinboardPinModel(
                            recordId = pin.recordId,
                            label = pin.label,
                            note = pin.note,
                            xNorm = pin.xNorm,
                            yNorm = pin.yNorm,
                            tone = pin.tone?.name?.lowercase(),
                        )
                    },
                ),
                bitmapLoader = bitmapProvider,
                onPinTap = { tapped ->
                    val binding = kind.pins.firstOrNull { it.recordId == tapped.recordId }?.onTap
                    if (binding != null) {
                        val params = if (binding.params.containsKey("record_id") || tapped.recordId.isBlank()) {
                            binding.params
                        } else {
                            binding.params + ("record_id" to FfiHolmValue.Text(tapped.recordId))
                        }
                        callbacks.onAction(FfiActionBinding(binding.action, params, binding.confirm), emptyMap())
                    }
                },
                onPinAdd = { xNorm, yNorm ->
                    kind.onPinAdd?.let { binding ->
                        val params = binding.params + mapOf(
                            "x" to FfiHolmValue.Float(xNorm),
                            "y" to FfiHolmValue.Float(yNorm),
                        )
                        callbacks.onAction(FfiActionBinding(binding.action, params, binding.confirm), emptyMap())
                    }
                },
                onFocusHeader = callbacks.onFocusNode?.let { fn ->
                    { fn(node.irNodeId, null, kind.title ?: "图钉标注板") }
                },
                modifier = modifier,
            )
        }

        is FfiFlatNodeKind.Filmstrip -> {
            val bitmapProvider: (String) -> android.graphics.Bitmap? = { id ->
                (callbacks.fullImageLoader(id) ?: callbacks.thumbnailLoader(id))?.asAndroidBitmap()
            }
            HolmFilmstrip(
                model = FilmstripModel(
                    title = kind.title,
                    tone = kind.tone?.name?.lowercase(),
                    items = kind.items.map { item ->
                        FilmstripItemModel(
                            recordId = item.recordId,
                            attachmentId = item.attachmentId,
                            dateLabel = item.dateLabel,
                            caption = item.caption,
                            hasThumb = item.hasThumb,
                        )
                    },
                ),
                bitmapLoader = bitmapProvider,
                onTapItem = { tapped ->
                    val binding = kind.items.firstOrNull { it.recordId == tapped.recordId }?.onTap
                    if (binding != null) {
                        val params = if (binding.params.containsKey("record_id") || tapped.recordId.isBlank()) {
                            binding.params
                        } else {
                            binding.params + ("record_id" to FfiHolmValue.Text(tapped.recordId))
                        }
                        callbacks.onAction(FfiActionBinding(binding.action, params, binding.confirm), emptyMap())
                    }
                },
                modifier = modifier,
                onFocusHeader = callbacks.onFocusNode?.let { fn ->
                    {
                        fn(
                            node.irNodeId,
                            null,
                            AiEntryPolicy.focusLabel(
                                kind,
                                kind.title,
                                Locale.getDefault().language.startsWith("zh"),
                            ),
                        )
                    }
                },
            )
        }

        is FfiFlatNodeKind.CompareSlider -> {
            val bitmapProvider: (String) -> android.graphics.Bitmap? = { id ->
                (callbacks.fullImageLoader(id) ?: callbacks.thumbnailLoader(id))?.asAndroidBitmap()
            }
            HolmCompareSlider(
                model = CompareSliderModel(
                    title = kind.title,
                    beforeLabel = kind.beforeLabel,
                    afterLabel = kind.afterLabel,
                    allowExportCard = kind.allowExportCard,
                    dualRecordMode = kind.dualRecordMode,
                    pairs = kind.pairs.map { pair ->
                        ComparePairItemModel(
                            recordId = pair.recordId,
                            beforeAttachmentId = pair.beforeAttachmentId,
                            afterAttachmentId = pair.afterAttachmentId,
                            dateLabel = pair.dateLabel,
                            title = pair.title,
                            beforeText = pair.beforeText,
                            afterText = pair.afterText,
                        )
                    },
                ),
                bitmapLoader = bitmapProvider,
                onFocusHeader = callbacks.onFocusNode?.let { fn ->
                    { fn(node.irNodeId, null, kind.title ?: "前后对比") }
                },
                modifier = modifier,
            )
        }

        is FfiFlatNodeKind.TactileDial -> {
            HolmTactileDial(
                model = TactileDialModel(
                    field = kind.field,
                    stateKey = kind.stateKey,
                    label = kind.label,
                    value = kind.value,
                    min = kind.min,
                    max = kind.max,
                    step = kind.step,
                    unit = kind.unit,
                    tone = kind.tone?.name?.lowercase(),
                ),
                onFocusHeader = callbacks.onFocusNode?.let { fn ->
                    { fn(node.irNodeId, null, kind.label ?: kind.field.orEmpty()) }
                },
                onChange = { updated ->
                    kind.stateKey?.let { key ->
                        callbacks.onStateChange(key, FfiHolmValue.Float(updated))
                    }
                    kind.onChange?.let { binding ->
                        val params = binding.params + ("value" to FfiHolmValue.Float(updated))
                        callbacks.onAction(FfiActionBinding(binding.action, params, binding.confirm), emptyMap())
                    }
                },
                modifier = modifier,
            )
        }

        is FfiFlatNodeKind.LayoutFrame -> {
            val isEn = Locale.getDefault().language != "zh"
            val frameLabel = AiEntryPolicy.focusLabel(kind, null, !isEn)
            val frameFocus = callbacks.onFocusNode?.let { fn ->
                { fn(node.irNodeId, null, frameLabel) }
            }
            Column(
                modifier = modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                // Item 101: entry lives in a top row OUTSIDE tab/carousel/view-lens switching.
                HolmModuleAiHeaderRow(title = frameLabel, onFocusHeader = frameFocus)
            if (kind.frameKind.equals("view_lens", ignoreCase = true)) {
                val lensRecords = children.mapIndexed { idx, child ->
                    val label = child.irNodeId.ifBlank { "${idx + 1}" }
                    ViewLensRecord(recordId = child.irNodeId.ifBlank { "lens_$idx" }, title = label)
                }
                HolmViewLens(
                    lenses = emptyList(),
                    records = lensRecords,
                    isEnglish = isEn,
                    modifier = Modifier.fillMaxWidth(),
                )
            } else {
                HolmLayoutFrame(
                    frameKind = kind.frameKind,
                    columns = kind.columns?.toInt() ?: 2,
                    tabs = children.mapIndexed { idx, child ->
                        FrameTabItem(id = child.irNodeId.ifBlank { "tab_$idx" }, label = child.irNodeId.ifBlank { "${idx + 1}" })
                    },
                    childCount = children.size,
                    modifier = Modifier.fillMaxWidth(),
                    renderChild = { index, childMod ->
                        RenderNode(
                            nodes = nodes,
                            node = children[index],
                            callbacks = callbacks,
                            serverFieldErrors = serverFieldErrors,
                            modifier = childMod,
                        )
                    },
                )
            }
            }
        }

        is FfiFlatNodeKind.VisualPlot -> {
            HolmVisualPlot(
                mark = VisualPlotMark.fromWire(kind.mark),
                points = kind.points.mapIndexed { idx, pt ->
                    val band = kind.bandRanges.getOrNull(idx)
                    VisualPlotPoint(
                        label = pt.xLabel,
                        value = pt.y,
                        bandLow = band?.low,
                        bandHigh = band?.high,
                    )
                },
                title = kind.title,
                yLabel = kind.yLabel,
                tone = kind.tone?.name?.lowercase(),
                referenceLines = kind.referenceLines.map { ref ->
                    PlotReferenceLineModel(
                        value = ref.value,
                        label = ref.label,
                        tone = ref.tone?.name?.lowercase(),
                        dashed = ref.dashed,
                    )
                },
                annotations = kind.annotations.map { ann ->
                    PlotAnnotationModel(
                        index = ann.index.toInt(),
                        label = ann.label,
                        tone = ann.tone.name.lowercase(),
                    )
                },
                crossFilterKey = kind.crossFilterKey,
                onSelectPoint = kind.onSelect?.let { binding ->
                    { pt, _ ->
                        val params = binding.params + mapOf(
                            "label" to FfiHolmValue.Text(pt.label),
                            "value" to FfiHolmValue.Float(pt.value),
                        )
                        callbacks.onAction(FfiActionBinding(binding.action, params, binding.confirm), emptyMap())
                    }
                },
                onFocusHeader = callbacks.onFocusNode?.let { fn ->
                    { fn(node.irNodeId, null, kind.title.orEmpty()) }
                },
                modifier = modifier,
            )
        }

        is FfiFlatNodeKind.PebbleJar -> {
            val isEn = Locale.getDefault().language != "zh"
            val pebbles = remember(kind.pebbles) {
                kind.pebbles.map { p ->
                    PebbleItemModel(
                        recordId = p.recordId,
                        label = p.label,
                        value = p.radius.coerceAtLeast(1.0),
                        tone = p.tone.name.lowercase(),
                    )
                }
            }
            HolmPebbleJar(
                items = pebbles,
                title = kind.title,
                jarShape = kind.jarShape,
                overflowCount = kind.overflowCount.toInt(),
                shakeEnabled = kind.shakeEnabled,
                isEnglish = isEn,
                onPebbleTap = kind.onPebbleTap?.let { binding ->
                    { pebble ->
                        val params = binding.params + ("record_id" to FfiHolmValue.Text(pebble.recordId))
                        callbacks.onAction(FfiActionBinding(binding.action, params, binding.confirm), emptyMap())
                    }
                },
                onFocusHeader = callbacks.onFocusNode?.let { fn ->
                    { fn(node.irNodeId, null, kind.title ?: if (isEn) "Pebble Jar" else "弹珠罐") }
                },
                modifier = modifier,
            )
        }

        is FfiFlatNodeKind.LivingScene -> {
            val vf = kind.vectorFrame
            val ds = kind.dioramaState
            val isChinese = Locale.getDefault().language.startsWith("zh")
            val sceneFocus = callbacks.onFocusNode?.let { fn ->
                { fn(node.irNodeId, null, AiEntryPolicy.focusLabel(kind, kind.title, isChinese)) }
            }
            when (AiEntryPolicy.livingSceneRoute(kind.sceneKind, ds != null)) {
                LivingSceneRoute.LIVING_DIORAMA -> {
                    val state = if (ds != null) {
                        DioramaSceneState(
                            dayPhase = ds.dayPhase.ifBlank { "day" },
                            weather = ds.weather.ifBlank { "sunny" },
                            flourishLevel = ds.flourishLevel.toInt().coerceIn(0, 4),
                            beaconLit = ds.beaconLit,
                        )
                    } else {
                        DioramaSceneState.fromLocalClock()
                    }
                    HolmLivingDiorama(
                        state = state,
                        title = kind.title,
                        caption = kind.caption,
                        onFocusHeader = sceneFocus,
                        modifier = modifier,
                    )
                }
                LivingSceneRoute.LIVE_VECTOR -> {
                    val preset = when (vf?.preset) {
                        uniffi.holm_ffi.FfiLiveVectorPreset.SPROUT_POT -> LiveVectorPresetKind.SPROUT_POT
                        uniffi.holm_ffi.FfiLiveVectorPreset.BUDGET_ORB -> LiveVectorPresetKind.BUDGET_ORB
                        uniffi.holm_ffi.FfiLiveVectorPreset.LIQUID_CUP -> LiveVectorPresetKind.LIQUID_CUP
                        null -> LiveVectorPresetKind.fromWire(kind.sceneKind)
                    }
                    val resolvedVal = vf?.value ?: 0.0
                    val resolvedMax = vf?.maxValue?.takeIf { it > 0.0 } ?: 100.0
                    HolmLiveVector(
                        preset = preset,
                        value = resolvedVal,
                        maxValue = resolvedMax,
                        title = kind.title,
                        caption = kind.caption,
                        tone = (vf?.tone ?: kind.tone)?.name?.lowercase(),
                        onFocusHeader = sceneFocus,
                        modifier = modifier,
                    )
                }
            }
        }

        is FfiFlatNodeKind.CreativeCanvas -> {
            val isEn = Locale.getDefault().language != "zh"
            when (kind.canvasKind.lowercase()) {
                "moodboard" -> HolmMoodboard(
                    items = emptyList(),
                    title = kind.title,
                    isEnglish = isEn,
                    thumbnailLoader = callbacks.thumbnailLoader,
                    onMoveItem = kind.onMoveItem?.let { binding ->
                        { recId, x, y ->
                            val params = binding.params + mapOf(
                                "record_id" to FfiHolmValue.Text(recId),
                                "x" to FfiHolmValue.Float(x.toDouble()),
                                "y" to FfiHolmValue.Float(y.toDouble()),
                            )
                            callbacks.onAction(FfiActionBinding(binding.action, params, binding.confirm), emptyMap())
                        }
                    },
                    onFocusHeader = callbacks.onFocusNode?.let { fn ->
                        { fn(node.irNodeId, null, kind.title ?: if (isEn) "Moodboard" else "情绪拼贴板") }
                    },
                    modifier = modifier,
                )
                else -> HolmNativeSketch(
                    title = kind.title,
                    baseAttachmentId = kind.baseAttachmentId,
                    isEnglish = isEn,
                    fullImageLoader = callbacks.fullImageLoader,
                    onSaveSketch = kind.onSaveSketch?.let { binding ->
                        { _ -> callbacks.onAction(binding, emptyMap()) }
                    },
                    onFocusHeader = callbacks.onFocusNode?.let { fn ->
                        { fn(node.irNodeId, null, kind.title ?: if (isEn) "Sketch canvas" else "手绘画布") }
                    },
                    modifier = modifier,
                )
            }
        }

        is FfiFlatNodeKind.CodeDiff -> {
            val shape = RoundedCornerShape(theme.cornerRadius)
            Column(
                modifier = modifier
                    .fillMaxWidth()
                    .clip(shape)
                    .background(theme.bgCard)
                    .border(1.dp, theme.border, shape)
                    .padding(theme.cardPadding),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    text = kind.title ?: kind.filePath ?: "Code Diff",
                    style = MaterialTheme.typography.titleSmall,
                    color = theme.textPrimary,
                )
                Text(
                    text = "+${kind.additions} / -${kind.deletions} (${kind.lines.size} lines)",
                    style = MaterialTheme.typography.bodySmall,
                    color = theme.textSecondary,
                )
            }
        }

        is FfiFlatNodeKind.LogStream -> {
            val shape = RoundedCornerShape(theme.cornerRadius)
            Column(
                modifier = modifier
                    .fillMaxWidth()
                    .clip(shape)
                    .background(theme.bgCard)
                    .border(1.dp, theme.border, shape)
                    .padding(theme.cardPadding),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    text = kind.title ?: "Log Stream",
                    style = MaterialTheme.typography.titleSmall,
                    color = theme.textPrimary,
                )
                Text(
                    text = "${kind.entries.size} log entries",
                    style = MaterialTheme.typography.bodySmall,
                    color = theme.textSecondary,
                )
            }
        }

        is FfiFlatNodeKind.JsonTree -> {
            val shape = RoundedCornerShape(theme.cornerRadius)
            Column(
                modifier = modifier
                    .fillMaxWidth()
                    .clip(shape)
                    .background(theme.bgCard)
                    .border(1.dp, theme.border, shape)
                    .padding(theme.cardPadding),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    text = kind.title ?: "JSON Tree",
                    style = MaterialTheme.typography.titleSmall,
                    color = theme.textPrimary,
                )
                Text(
                    text = kind.parseError ?: kind.rootSummary.ifBlank { "${kind.nodes.size} nodes" },
                    style = MaterialTheme.typography.bodySmall,
                    color = theme.textSecondary,
                )
            }
        }

        is FfiFlatNodeKind.ArtifactCanvas -> {
            val shape = RoundedCornerShape(theme.cornerRadius)
            Column(
                modifier = modifier
                    .fillMaxWidth()
                    .clip(shape)
                    .background(theme.bgCard)
                    .border(1.dp, theme.border, shape)
                    .padding(theme.cardPadding),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    text = kind.title ?: "Visual Verification",
                    style = MaterialTheme.typography.titleSmall,
                    color = theme.textPrimary,
                )
                Text(
                    text = "${kind.items.size} items · ${kind.checks.size} checks",
                    style = MaterialTheme.typography.bodySmall,
                    color = theme.textSecondary,
                )
            }
        }

        is FfiFlatNodeKind.NodeGraph -> {
            val shape = RoundedCornerShape(theme.cornerRadius)
            Column(
                modifier = modifier
                    .fillMaxWidth()
                    .clip(shape)
                    .background(theme.bgCard)
                    .border(1.dp, theme.border, shape)
                    .padding(theme.cardPadding),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    text = kind.title ?: "Topology",
                    style = MaterialTheme.typography.titleSmall,
                    color = theme.textPrimary,
                )
                Text(
                    text = "${kind.nodes.size} nodes · ${kind.edges.size} edges",
                    style = MaterialTheme.typography.bodySmall,
                    color = theme.textSecondary,
                )
            }
        }

        is FfiFlatNodeKind.IntervalTrack -> {
            val shape = RoundedCornerShape(theme.cornerRadius)
            Column(
                modifier = modifier
                    .fillMaxWidth()
                    .clip(shape)
                    .background(theme.bgCard)
                    .border(1.dp, theme.border, shape)
                    .padding(theme.cardPadding),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    text = kind.title ?: "Timeline Track",
                    style = MaterialTheme.typography.titleSmall,
                    color = theme.textPrimary,
                )
                Text(
                    text = "${kind.intervals.size} intervals · ${kind.totalMs}${kind.unitLabel ?: "ms"}",
                    style = MaterialTheme.typography.bodySmall,
                    color = theme.textSecondary,
                )
            }
        }

        is FfiFlatNodeKind.ErrorPlaceholder -> {
            val shape = RoundedCornerShape(theme.cornerRadius)
            Column(
                modifier = modifier
                    .fillMaxWidth()
                    .clip(shape)
                    .background(theme.warning.copy(alpha = 0.08f))
                    .border(1.dp, theme.warning.copy(alpha = 0.5f), shape)
                    .padding(theme.cardPadding),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Icon(Icons.Outlined.ErrorOutline, contentDescription = null, tint = theme.warning)
                    Text(
                        text = stringResource(R.string.error_placeholder_title),
                        style = MaterialTheme.typography.titleMedium,
                        color = theme.textPrimary,
                    )
                }
                Text(
                    text = kind.message,
                    style = MaterialTheme.typography.bodyMedium,
                    color = theme.textSecondary,
                )
                TextButton(onClick = { callbacks.onFixInShaper(kind.suggestedFixPrompt) }) {
                    Text(stringResource(R.string.error_placeholder_action))
                }
            }
        }
    }
}

@Composable
private fun ButtonLabelContent(icon: String?, label: String) {
    if (!icon.isNullOrBlank()) {
        Icon(
            imageVector = IconMapper.fromSymbolName(icon),
            contentDescription = null,
            modifier = Modifier.size(16.dp),
        )
        Spacer(Modifier.width(6.dp))
    }
    Text(label, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

private fun toneToColor(
    tone: FfiTone?,
    neutral: Color,
    accent: Color,
    positive: Color,
    warning: Color,
    danger: Color,
): Color = when (tone) {
    FfiTone.ACCENT -> accent
    FfiTone.POSITIVE -> positive
    FfiTone.WARNING -> warning
    FfiTone.DANGER -> danger
    else -> neutral
}

internal fun resolveFieldInputLabelText(
    spec: uniffi.holm_ffi.FfiFlatNodeKind.FieldInput,
    showRequiredAsterisk: Boolean = true,
): String {
    val labelText = if (spec.required) {
        if (showRequiredAsterisk) "${spec.label} *" else spec.label
    } else {
        spec.label
    }
    return labelText
}
