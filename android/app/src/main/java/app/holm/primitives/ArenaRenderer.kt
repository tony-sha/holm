package app.holm.primitives

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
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
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.holm.R
import app.holm.agent.AgentPendingImage
import app.holm.agent.SmartFormBarSummary
import app.holm.agent.SmartFormFillBar
import app.holm.agent.SmartFormFillProvider
import app.holm.theme.LocalHolmTheme
import app.holm.ui.HolmReducedMotion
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

data class ArenaCallbacks(
    val onAction: (binding: FfiActionBinding, formDraft: Map<String, FfiHolmValue>) -> Unit,
    val onStateChange: (stateKey: String, value: FfiHolmValue) -> Unit,
    val onFixInShaper: (suggestedPrompt: String) -> Unit = {},
    val thumbnailLoader: (String) -> androidx.compose.ui.graphics.ImageBitmap? = { null },
    val fullImageLoader: (String) -> androidx.compose.ui.graphics.ImageBitmap? = thumbnailLoader,
    val onFocusNode: ((nodeId: String, recordId: String?, label: String) -> Unit)? = null,
    val smartFormFillProvider: SmartFormFillProvider? = null,
)

/**
 * Flat non-recursive renderer covering all 20 Holm IR primitives + ErrorPlaceholder.
 */
@Composable
fun ArenaRenderer(
    arena: FfiResolvedArena,
    callbacks: ArenaCallbacks,
    serverFieldErrors: Map<String, String> = emptyMap(),
    modifier: Modifier = Modifier,
) {
    val root = arena.nodes.getOrNull(arena.rootIndex.toInt()) ?: return
    val crossFilterState = remember(arena.rootIndex) { HolmCrossFilterState() }
    val isEn = Locale.getDefault().language != "zh"
    androidx.compose.runtime.CompositionLocalProvider(LocalHolmCrossFilter provides crossFilterState) {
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
                children.forEach { child ->
                    RenderNode(nodes, child, callbacks, serverFieldErrors)
                }
            }
        }

        is FfiFlatNodeKind.Section -> {
            Column(
                modifier = modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (!kind.title.isNullOrBlank()) {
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
            Row(
                modifier = modifier.fillMaxWidth(),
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
            val shape = RoundedCornerShape(theme.cornerRadius)
            Column(
                modifier = modifier
                    .fillMaxWidth()
                    .clip(shape)
                    .background(theme.bgCard)
                    .border(theme.borderWidth, theme.border, shape),
            ) {
                children.forEachIndexed { idx, child ->
                    val onDelete = kind.onDeleteActions.getOrNull(idx)
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Box(modifier = Modifier.weight(1f)) {
                            RenderNode(nodes, child, callbacks, serverFieldErrors)
                        }
                        if (onDelete != null) {
                            IconButton(
                                onClick = { callbacks.onAction(onDelete, emptyMap()) },
                            ) {
                                Icon(
                                    imageVector = Icons.Outlined.Delete,
                                    contentDescription = stringResource(R.string.action_delete),
                                    tint = theme.danger,
                                )
                            }
                        }
                    }
                    if (idx < children.lastIndex && !kind.isEmpty) {
                        HorizontalDivider(color = theme.border)
                    }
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
                    Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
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
                                maxLines = 1,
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
            Column(
                modifier = modifier
                    .fillMaxWidth()
                    .padding(vertical = 28.dp, horizontal = 16.dp),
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
            Row(
                modifier = modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                children.forEach { child ->
                    RenderNode(nodes, child, callbacks, serverFieldErrors)
                }
            }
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
                    callbacks.onStateChange(kind.stateKey, FfiHolmValue.Text(it))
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
            val fieldSpecs = remember(children) {
                children.mapNotNull { c ->
                    val fi = c.kind as? FfiFlatNodeKind.FieldInput ?: return@mapNotNull null
                    FormFieldSpec(
                        field = fi.field,
                        fieldType = fi.fieldType,
                        label = fi.label,
                        required = fi.required,
                        min = fi.min,
                        max = fi.max,
                        enumValues = fi.enumValues,
                    )
                }
            }
            val nowMs = remember(node.renderId) { System.currentTimeMillis() }
            val draftMap = remember(node.renderId, kind.initialValues, kind.fieldDefaults) {
                mutableStateMapOf<String, FfiHolmValue>().apply {
                    putAll(HolmFormHelpers.buildInitialFormDraft(kind, fieldSpecs, nowMs))
                }
            }
            val localErrors = remember(node.renderId) { mutableStateMapOf<String, String>() }
            val mergedErrors = localErrors + serverFieldErrors
            val fieldSources = remember(node.renderId) { mutableStateMapOf<String, FormFieldProvenance>() }
            val estimationNotes = remember(node.renderId) { mutableStateMapOf<String, String>() }
            var quickAdjustments by remember(node.renderId) { mutableStateOf<List<SmartFormQuickAdjustment>>(emptyList()) }
            var undoSnapshot by remember(node.renderId) { mutableStateOf<SmartFormUndoSnapshot?>(null) }
            var lastBarSummary by remember(node.renderId) { mutableStateOf<SmartFormBarSummary?>(null) }
            var pendingAttachedImage by remember(node.renderId) { mutableStateOf<AgentPendingImage?>(null) }
            var shimmerFields by remember(node.renderId) { mutableStateOf<Set<String>>(emptySet()) }
            val reduceMotion = rememberHolmReducedMotion()

            LaunchedEffect(shimmerFields) {
                if (shimmerFields.isNotEmpty()) {
                    delay(HolmReducedMotion.durationMillis(600, reduceMotion).toLong())
                    shimmerFields = emptySet()
                }
            }

            val hasManualValue = fieldSpecs.any { spec ->
                HolmFormHelpers.isNonEmptyValue(draftMap[spec.field]) &&
                    (fieldSources[spec.field] == null || fieldSources[spec.field] == FormFieldProvenance.MANUAL)
            }
            val hasEmptyField = fieldSpecs.any { spec ->
                !HolmFormHelpers.isNonEmptyValue(draftMap[spec.field])
            }

            val shape = RoundedCornerShape(theme.cornerRadius)
            Column(
                modifier = modifier
                    .fillMaxWidth()
                    .clip(shape)
                    .background(theme.bgCard)
                    .border(theme.borderWidth, theme.border, shape)
                    .padding(theme.cardPadding),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                callbacks.smartFormFillProvider?.let { fillProvider ->
                    SmartFormFillBar(
                        entity = kind.entity,
                        hasManualValue = hasManualValue,
                        hasEmptyField = hasEmptyField,
                        currentValues = draftMap.toMap(),
                        provider = fillProvider,
                        lastSummary = lastBarSummary,
                        onResult = { outcome, attachedImage ->
                            val (nextDraft, nextSources, newlyFilled, snapshot) =
                                HolmFormHelpers.applySmartFormFill(
                                    currentDraft = draftMap,
                                    currentSources = fieldSources,
                                    currentNotes = estimationNotes,
                                    currentAdjustments = quickAdjustments,
                                    outcome = outcome,
                                )
                            draftMap.clear()
                            draftMap.putAll(nextDraft)
                            fieldSources.clear()
                            fieldSources.putAll(nextSources)
                            estimationNotes.putAll(outcome.estimationNotes)
                            if (outcome.quickAdjustments.isNotEmpty()) {
                                quickAdjustments = outcome.quickAdjustments
                            }
                            undoSnapshot = snapshot
                            if (attachedImage != null) {
                                pendingAttachedImage = attachedImage
                            }
                            shimmerFields = newlyFilled.filter { fieldSources[it] == FormFieldProvenance.EXTRACTED }.toSet()
                            val estimatedCount = newlyFilled.count { fieldSources[it] == FormFieldProvenance.ESTIMATED }
                            lastBarSummary = if (newlyFilled.isNotEmpty()) {
                                SmartFormBarSummary(
                                    filledCount = newlyFilled.size,
                                    estimatedCount = estimatedCount,
                                    isOfflineFallback = outcome.isOfflineFallback,
                                )
                            } else {
                                null
                            }
                            newlyFilled.forEach { localErrors.remove(it) }
                        },
                        onUndo = {
                            val snap = undoSnapshot ?: return@SmartFormFillBar
                            draftMap.clear()
                            draftMap.putAll(snap.previousDraft)
                            fieldSources.clear()
                            fieldSources.putAll(snap.previousSources)
                            estimationNotes.clear()
                            estimationNotes.putAll(snap.previousNotes)
                            quickAdjustments = snap.previousAdjustments
                            undoSnapshot = null
                            lastBarSummary = null
                            shimmerFields = emptySet()
                        },
                    )
                }

                children.forEach { child ->
                    val fi = child.kind as? FfiFlatNodeKind.FieldInput
                    val dial = child.kind as? FfiFlatNodeKind.TactileDial
                    if (fi != null) {
                        FormFieldInputRow(
                            spec = fi,
                            value = draftMap[fi.field],
                            error = mergedErrors[fi.field],
                            provenance = fieldSources[fi.field],
                            showShimmer = fi.field in shimmerFields,
                            estimationNote = estimationNotes[fi.field],
                            quickAdjustments = quickAdjustments.filter { it.field == fi.field },
                            onValueChange = { updated ->
                                draftMap[fi.field] = updated
                                fieldSources[fi.field] = FormFieldProvenance.MANUAL
                                estimationNotes.remove(fi.field)
                                localErrors.remove(fi.field)
                            },
                        )
                    } else if (dial != null) {
                        val existing = dial.field?.let { fieldName ->
                            when (val v = draftMap[fieldName]) {
                                is FfiHolmValue.Float -> v.value
                                is FfiHolmValue.Int -> v.value.toDouble()
                                else -> null
                            }
                        }
                        HolmTactileDial(
                            model = TactileDialModel(
                                field = dial.field,
                                stateKey = dial.stateKey,
                                label = dial.label,
                                value = dial.value,
                                min = dial.min,
                                max = dial.max,
                                step = dial.step,
                                unit = dial.unit,
                                tone = dial.tone?.name?.lowercase(),
                            ),
                            externalValue = existing,
                            onChange = { updated ->
                                dial.field?.let { fieldName ->
                                    draftMap[fieldName] = FfiHolmValue.Float(updated)
                                    localErrors.remove(fieldName)
                                }
                                dial.stateKey?.let { key ->
                                    callbacks.onStateChange(key, FfiHolmValue.Float(updated))
                                }
                                dial.onChange?.let { binding ->
                                    val params = binding.params + ("value" to FfiHolmValue.Float(updated))
                                    callbacks.onAction(FfiActionBinding(binding.action, params, binding.confirm), emptyMap())
                                }
                            },
                        )
                    } else {
                        RenderNode(nodes, child, callbacks, serverFieldErrors)
                    }
                }

                Button(
                    onClick = {
                        when (val result = HolmFormHelpers.validateFormDraft(draftMap, kind, fieldSpecs, System.currentTimeMillis())) {
                            is FormValidationResult.Invalid -> {
                                localErrors.clear()
                                localErrors.putAll(result.errors)
                            }
                            is FormValidationResult.Valid -> {
                                localErrors.clear()
                                callbacks.onAction(
                                    FfiActionBinding(action = kind.submitAction, params = emptyMap(), confirm = null),
                                    result.payload,
                                )
                            }
                        }
                    },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(kind.submitLabel ?: stringResource(R.string.form_submit_default))
                }
            }
        }

        is FfiFlatNodeKind.FieldInput -> {
            // Normally rendered inside Form; standalone fallback avoids silent drop.
            FormFieldInputRow(
                spec = kind,
                value = null,
                error = serverFieldErrors[kind.field],
                onValueChange = {},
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
            )
        }

        is FfiFlatNodeKind.Timeline -> {
            val isEn = Locale.getDefault().language != "zh"
            HolmTimeline(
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
                onPointClick = { pt ->
                    val binding = kind.points.firstOrNull { it.recordId == pt.recordId }?.onTap
                    if (binding != null) {
                        callbacks.onAction(binding, emptyMap())
                    }
                },
            )
        }

        is FfiFlatNodeKind.StampGrid -> {
            HolmStampGrid(
                model = StampGridModel(
                    title = kind.title,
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
                modifier = modifier,
            )
        }

        is FfiFlatNodeKind.RandomPicker -> {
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
            )
        }

        is FfiFlatNodeKind.MediaGallery -> {
            HolmMediaGallery(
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
                        )
                    },
                ),
                bitmapLoader = bitmapProvider,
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
            if (kind.frameKind.equals("view_lens", ignoreCase = true)) {
                val lensRecords = children.mapIndexed { idx, child ->
                    val label = child.irNodeId.ifBlank { "${idx + 1}" }
                    ViewLensRecord(recordId = child.irNodeId.ifBlank { "lens_$idx" }, title = label)
                }
                HolmViewLens(
                    lenses = emptyList(),
                    records = lensRecords,
                    isEnglish = isEn,
                    modifier = modifier,
                )
            } else {
                HolmLayoutFrame(
                    frameKind = kind.frameKind,
                    columns = kind.columns?.toInt() ?: 2,
                    tabs = children.mapIndexed { idx, child ->
                        FrameTabItem(id = child.irNodeId.ifBlank { "tab_$idx" }, label = child.irNodeId.ifBlank { "${idx + 1}" })
                    },
                    childCount = children.size,
                    modifier = modifier,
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

        is FfiFlatNodeKind.VisualPlot -> {
            HolmVisualPlot(
                mark = VisualPlotMark.fromWire(kind.mark),
                points = kind.points.map { VisualPlotPoint(label = it.xLabel, value = it.y) },
                title = kind.title,
                yLabel = kind.yLabel,
                tone = kind.tone?.name?.lowercase(),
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
                modifier = modifier,
            )
        }

        is FfiFlatNodeKind.PebbleJar -> {
            val isEn = Locale.getDefault().language != "zh"
            HolmPebbleJar(
                items = emptyList(),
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
                modifier = modifier,
            )
        }

        is FfiFlatNodeKind.LivingScene -> {
            when (kind.sceneKind.lowercase()) {
                "living_diorama" -> HolmLivingDiorama(
                    state = DioramaSceneState.fromLocalClock(),
                    title = kind.title,
                    caption = kind.caption,
                    modifier = modifier,
                )
                else -> HolmLiveVector(
                    preset = LiveVectorPresetKind.LIQUID_CUP,
                    value = 0.0,
                    maxValue = 100.0,
                    title = kind.title,
                    caption = kind.caption,
                    tone = kind.tone?.name?.lowercase(),
                    modifier = modifier,
                )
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
                    modifier = modifier,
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
private fun FormFieldInputRow(
    spec: FfiFlatNodeKind.FieldInput,
    value: FfiHolmValue?,
    error: String?,
    onValueChange: (FfiHolmValue) -> Unit,
    provenance: FormFieldProvenance? = null,
    showShimmer: Boolean = false,
    estimationNote: String? = null,
    quickAdjustments: List<SmartFormQuickAdjustment> = emptyList(),
) {
    val theme = LocalHolmTheme.current
    val reduceMotion = rememberHolmReducedMotion()
    val isChinese = remember { Locale.getDefault().language.startsWith("zh") }
    var showEstimateDetails by remember(spec.field) { mutableStateOf(false) }

    // 0.6s gentle shimmer for newly extracted fields; zero highlight for MANUAL (silent protection).
    val shimmerBg by animateColorAsState(
        targetValue = if (showShimmer) theme.accent.copy(alpha = 0.14f) else Color.Transparent,
        animationSpec = tween(HolmReducedMotion.durationMillis(600, reduceMotion)),
        label = "extract_shimmer",
    )
    val labelText = if (spec.required) "${spec.label} *" else spec.label
    val isEstimated = provenance == FormFieldProvenance.ESTIMATED

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .background(shimmerBg),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        // ONLY "✦ 估算" fields show a lightweight amber micro-badge (Design v3 §1.3 UE-5).
        if (isEstimated) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.End,
            ) {
                Surface(
                    shape = RoundedCornerShape(999.dp),
                    color = theme.warning.copy(alpha = 0.16f),
                    border = BorderStroke(1.dp, theme.warning.copy(alpha = 0.45f)),
                    modifier = Modifier.clickable { showEstimateDetails = !showEstimateDetails },
                ) {
                    Text(
                        text = if (isChinese) "✦ 估算" else "✦ Est.",
                        style = MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.SemiBold),
                        color = theme.warning,
                        modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                    )
                }
            }
        }

        when (spec.fieldType) {
        FfiFieldType.BOOL -> {
            val checked = (value as? FfiHolmValue.Bool)?.value ?: false
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(labelText, style = MaterialTheme.typography.bodyLarge)
                    Switch(
                        checked = checked,
                        onCheckedChange = { onValueChange(FfiHolmValue.Bool(it)) },
                    )
                }
                if (!error.isNullOrBlank()) {
                    Text(error, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.labelSmall)
                }
            }
        }

        FfiFieldType.ENUM -> {
            val options = spec.enumValues.orEmpty()
            var expanded by remember { mutableStateOf(false) }
            val current = HolmFormHelpers.valueAsText(value).ifBlank { options.firstOrNull().orEmpty() }
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Box(modifier = Modifier.fillMaxWidth()) {
                    OutlinedTextField(
                        value = current,
                        onValueChange = {},
                        readOnly = true,
                        label = { Text(labelText) },
                        isError = !error.isNullOrBlank(),
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable { expanded = true },
                        trailingIcon = {
                            TextButton(onClick = { expanded = true }) {
                                Text(stringResource(R.string.form_enum_select, spec.label))
                            }
                        },
                    )
                    DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
                        options.forEach { opt ->
                            DropdownMenuItem(
                                text = { Text(opt) },
                                onClick = {
                                    expanded = false
                                    onValueChange(FfiHolmValue.Text(opt))
                                },
                            )
                        }
                    }
                }
                if (!error.isNullOrBlank()) {
                    Text(error, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.labelSmall)
                }
            }
        }

        FfiFieldType.TIMESTAMP -> {
            val ts = when (value) {
                is FfiHolmValue.TimestampMs -> value.value
                is FfiHolmValue.Int -> value.value
                else -> System.currentTimeMillis()
            }
            val formatter = remember { SimpleDateFormat("yyyy-MM-dd HH:mm", Locale.getDefault()) }
            val display = formatter.format(Date(ts))
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                OutlinedTextField(
                    value = display,
                    onValueChange = {},
                    readOnly = true,
                    label = { Text(labelText) },
                    isError = !error.isNullOrBlank(),
                    trailingIcon = {
                        TextButton(onClick = { onValueChange(FfiHolmValue.TimestampMs(System.currentTimeMillis())) }) {
                            Text(stringResource(R.string.form_date_pick))
                        }
                    },
                    modifier = Modifier.fillMaxWidth(),
                )
                if (!error.isNullOrBlank()) {
                    Text(error, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.labelSmall)
                }
            }
        }

        FfiFieldType.NUMBER -> {
            val text = HolmFormHelpers.valueAsText(value)
            OutlinedTextField(
                value = text,
                onValueChange = { onValueChange(FfiHolmValue.Text(it)) },
                label = { Text(labelText) },
                placeholder = spec.placeholder?.let { { Text(it) } },
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal),
                singleLine = true,
                isError = !error.isNullOrBlank(),
                supportingText = error?.let { { Text(it) } },
                modifier = Modifier.fillMaxWidth(),
            )
        }

        else -> {
            val text = HolmFormHelpers.valueAsText(value)
            OutlinedTextField(
                value = text,
                onValueChange = { onValueChange(FfiHolmValue.Text(it)) },
                label = { Text(labelText) },
                placeholder = spec.placeholder?.let { { Text(it) } },
                singleLine = true,
                isError = !error.isNullOrBlank(),
                supportingText = error?.let { { Text(it) } },
                modifier = Modifier.fillMaxWidth(),
            )
        }
        }

        if (isEstimated && showEstimateDetails && (!estimationNote.isNullOrBlank() || quickAdjustments.isNotEmpty())) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(8.dp))
                    .background(theme.warning.copy(alpha = 0.08f))
                    .padding(horizontal = 10.dp, vertical = 6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                if (!estimationNote.isNullOrBlank()) {
                    Text(
                        text = estimationNote,
                        style = MaterialTheme.typography.labelSmall,
                        color = theme.textSecondary,
                    )
                }
                if (quickAdjustments.isNotEmpty()) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .horizontalScroll(rememberScrollState()),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        quickAdjustments.forEach { adj ->
                            FilterChip(
                                selected = HolmFormHelpers.valueAsText(value) == HolmFormHelpers.valueAsText(adj.value),
                                onClick = {
                                    onValueChange(adj.value)
                                    showEstimateDetails = false
                                },
                                label = { Text(adj.label, style = MaterialTheme.typography.labelSmall) },
                            )
                        }
                    }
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
