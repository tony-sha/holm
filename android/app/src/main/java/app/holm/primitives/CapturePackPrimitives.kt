package app.holm.primitives

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.ErrorOutline
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.DragIndicator
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.KeyboardArrowUp
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Schedule
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.isMetaPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import app.holm.R
import app.holm.agent.AgentPendingImage
import app.holm.agent.DecisionFollowupLogic
import app.holm.agent.SmartFormAttachmentStrip
import app.holm.agent.SmartFormFillBar
import app.holm.core.SeedLocalizationOverlay
import app.holm.theme.LocalHolmTheme
import app.holm.ui.FormSubmitMeta
import app.holm.ui.HolmReducedMotion
import app.holm.ui.rememberHolmReducedMotion
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.holm_ffi.FfiActionBinding
import uniffi.holm_ffi.FfiFieldInputRole
import uniffi.holm_ffi.FfiFieldInputStyle
import uniffi.holm_ffi.FfiFieldType
import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiFlatResolvedNode
import uniffi.holm_ffi.FfiFormMode
import uniffi.holm_ffi.FfiFormPresentation
import uniffi.holm_ffi.FfiHolmValue
import uniffi.holm_ffi.FfiPromptStarterItem
import uniffi.holm_ffi.FfiSmartFormMode
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale
import kotlin.math.hypot

/**
 * Carries the parent `FfiFlatNodeKind.List.unfilteredTotalCount` into descendant `EmptyState`
 * nodes so `PromptStarter` renders ONLY on true 0-record cold start, never on filtered-empty.
 */
val LocalParentListUnfilteredCount = staticCompositionLocalOf<UInt?> { null }

private const val AI_GREEN_FLASH_DURATION_MS = 1200

private fun Modifier.dashedRoundedBorder(
    color: Color,
    cornerRadius: Dp,
    strokeWidth: Dp = 1.dp,
): Modifier = this.drawBehind {
    val strokePx = strokeWidth.toPx()
    val radiusPx = cornerRadius.toPx()
    drawRoundRect(
        color = color,
        cornerRadius = CornerRadius(radiusPx, radiusPx),
        style = Stroke(
            width = strokePx,
            pathEffect = PathEffect.dashPathEffect(floatArrayOf(12f, 8f), 0f),
        ),
    )
}

private fun Modifier.dismissKeyboardNonConsuming(
    onOutsideTap: () -> Unit,
): Modifier = this.pointerInput(onOutsideTap) {
    awaitEachGesture {
        val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
        val downPos = down.position
        val downTime = System.currentTimeMillis()
        var moved = false
        while (true) {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            val ch = event.changes.firstOrNull { it.id == down.id } ?: break
            if (hypot((ch.position.x - downPos.x).toDouble(), (ch.position.y - downPos.y).toDouble()) >= viewConfiguration.touchSlop) {
                moved = true
            }
            if (!ch.pressed) {
                if (!moved && (System.currentTimeMillis() - downTime) < 250L) {
                    if (event.changes.none { it.isConsumed }) {
                        onOutsideTap()
                    }
                }
                break
            }
        }
    }
}

private fun extractFieldSpecs(children: List<FfiFlatResolvedNode>): List<FormFieldSpec> =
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

private fun dispatchFormSubmission(
    callbacks: ArenaCallbacks,
    draftStore: FormDraftStore,
    formKey: FormDraftKey,
    form: FfiFlatNodeKind.Form,
    fields: List<FormFieldSpec>,
    payload: Map<String, FfiHolmValue>,
    pendingAttachment: AgentPendingImage?,
    serverErrorsEmpty: Boolean,
    onCompleted: ((Boolean) -> Unit)? = null,
) {
    val sanitizedPayload = HolmFormHelpers.stripSystemFields(payload, form.systemFields)
    val binding = FfiActionBinding(action = form.submitAction, params = emptyMap(), confirm = null)
    val meta = FormSubmitMeta(
        formKey = formKey,
        entity = form.entity,
        mode = form.mode,
        recordId = form.recordId,
        systemFields = form.systemFields,
        mediaField = HolmFormHelpers.detectMediaField(fields),
        bindFieldName = HolmFormHelpers.resolveAttachmentBindField(fields),
        pendingAttachment = pendingAttachment,
        onCompleted = onCompleted,
    )
    val customHandler = callbacks.onFormSubmit
    if (customHandler != null) {
        customHandler(binding, sanitizedPayload, meta)
    } else {
        callbacks.onAction(binding, sanitizedPayload)
        if (serverErrorsEmpty) {
            draftStore.clearDraft(formKey)
        }
        onCompleted?.invoke(serverErrorsEmpty)
    }
}

private fun resolveEffectiveServerErrors(
    formNodeId: String,
    callbacks: ArenaCallbacks,
    serverFieldErrors: Map<String, String>,
): Map<String, String> {
    if (serverFieldErrors.isEmpty()) return emptyMap()
    val targetId = callbacks.lastErrorFormNodeId
    return if (targetId == null || targetId == formNodeId) serverFieldErrors else emptyMap()
}

private fun collectUnmatchedServerErrors(
    children: List<FfiFlatResolvedNode>,
    effectiveServerErrors: Map<String, String>,
): List<String> {
    if (effectiveServerErrors.isEmpty()) return emptyList()
    val matchedKeys = LinkedHashSet<String>()
    for (child in children) {
        val fi = child.kind as? FfiFlatNodeKind.FieldInput ?: continue
        matchedKeys.add(child.irNodeId)
        matchedKeys.add(fi.field)
    }
    return effectiveServerErrors.entries
        .filter { (k, msg) -> k !in matchedKeys && msg.isNotBlank() }
        .map { it.value }
        .distinct()
}

@Composable
private fun FormLevelErrorBanner(
    formNodeId: String,
    messages: List<String>,
    modifier: Modifier = Modifier,
) {
    if (messages.isEmpty()) return
    val theme = LocalHolmTheme.current
    Row(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .background(theme.danger.copy(alpha = 0.10f))
            .border(1.dp, theme.danger.copy(alpha = 0.40f), RoundedCornerShape(10.dp))
            .padding(horizontal = 10.dp, vertical = 8.dp)
            .testTag("form_error_banner_$formNodeId"),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(
            imageVector = Icons.Outlined.ErrorOutline,
            contentDescription = null,
            tint = theme.danger,
            modifier = Modifier.size(16.dp),
        )
        Text(
            text = messages.joinToString("\n"),
            style = MaterialTheme.typography.labelMedium,
            color = theme.danger,
            modifier = Modifier.weight(1f),
        )
    }
}

// ============================================================================
// 1. A10.7: QuickActionBar (`FfiFlatNodeKind.ActionChips` + inline `custom_form`)
// ============================================================================

@Composable
internal fun HolmQuickActionBar(
    nodes: List<FfiFlatResolvedNode>,
    node: FfiFlatResolvedNode,
    kind: FfiFlatNodeKind.ActionChips,
    chipChildren: List<FfiFlatResolvedNode>,
    callbacks: ArenaCallbacks,
    serverFieldErrors: Map<String, String>,
    renderChild: @Composable (FfiFlatResolvedNode) -> Unit,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    val isChinese = remember { Locale.getDefault().language.startsWith("zh") }
    val draftStore = LocalFormDraftStore.current ?: callbacks.draftStore ?: remember { FormDraftStore() }

    val customFormNode = remember(kind.customFormNodeIndex, nodes) {
        kind.customFormNodeIndex?.let { nodes.getOrNull(it.toInt()) }
    }
    val customForm = customFormNode?.kind as? FfiFlatNodeKind.Form
    val customChildren = remember(customFormNode, nodes) {
        customFormNode?.childrenIndices?.mapNotNull { nodes.getOrNull(it.toInt()) }.orEmpty()
    }
    var customExpanded by remember(node.irNodeId) { mutableStateOf(false) }

    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            chipChildren.forEach { child ->
                renderChild(child)
            }
            if (customFormNode != null && customForm != null) {
                val toggleLabel = kind.customLabel?.takeIf { it.isNotBlank() }
                    ?: if (isChinese) "+ 自定义" else "+ Custom"
                val capsuleShape = RoundedCornerShape(999.dp)
                Box(
                    modifier = Modifier
                        .sizeIn(minHeight = 34.dp)
                        .clip(capsuleShape)
                        .background(
                            if (customExpanded) theme.accent.copy(alpha = 0.14f) else theme.bgCard.copy(alpha = 0.7f),
                        )
                        .dashedRoundedBorder(
                            color = if (customExpanded) theme.accent else theme.border,
                            cornerRadius = 999.dp,
                        )
                        .clickable { customExpanded = !customExpanded }
                        .padding(horizontal = 12.dp, vertical = 6.dp)
                        .testTag("quick_action_custom_toggle_${node.irNodeId}"),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = toggleLabel,
                        style = MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.Medium),
                        color = if (customExpanded) theme.accent else theme.textPrimary,
                        maxLines = 1,
                    )
                }
            }
        }

        AnimatedVisibility(visible = customExpanded && customFormNode != null && customForm != null) {
            if (customFormNode != null && customForm != null) {
                val formKey = remember(callbacks.activeViewId, customFormNode.irNodeId) {
                    FormDraftKey(viewId = callbacks.activeViewId, formNodeId = customFormNode.irNodeId)
                }
                val fieldSpecs = remember(customChildren) { extractFieldSpecs(customChildren) }
                val nowMs = remember(customFormNode.renderId) { System.currentTimeMillis() }
                LaunchedEffect(formKey, customForm.fieldDefaults) {
                    draftStore.hydrateIfNeeded(formKey, customForm, fieldSpecs, nowMs)
                }
                val currentDraft = draftStore.draft(formKey)
                val localErrors = draftStore.localErrors(formKey)
                val effectiveServerErrors = resolveEffectiveServerErrors(
                    formNodeId = customFormNode.irNodeId,
                    callbacks = callbacks,
                    serverFieldErrors = serverFieldErrors,
                )
                val unmatchedErrors = collectUnmatchedServerErrors(customChildren, effectiveServerErrors)

                Surface(
                    modifier = Modifier
                        .fillMaxWidth()
                        .testTag("quick_action_custom_form_${node.irNodeId}"),
                    shape = RoundedCornerShape(theme.cornerRadius),
                    color = theme.bgCard,
                    border = BorderStroke(1.dp, theme.border),
                ) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        customChildren.forEach { child ->
                            val fi = child.kind as? FfiFlatNodeKind.FieldInput ?: return@forEach
                            val fieldErr = localErrors[fi.field]
                                ?: effectiveServerErrors[child.irNodeId]
                                ?: effectiveServerErrors[fi.field]
                            HolmFormFieldInputRow(
                                spec = fi,
                                value = currentDraft[fi.field],
                                error = fieldErr,
                                provenance = draftStore.provenance(formKey, fi.field),
                                showShimmer = false,
                                islandId = callbacks.islandId,
                                showRequiredAsterisk = false,
                                onValueChange = { updated ->
                                    val liveErr = if (fi.fieldType == FfiFieldType.NUMBER && updated is FfiHolmValue.Text) {
                                        fieldSpecs.firstOrNull { it.field == fi.field }?.let { fs ->
                                            HolmFormHelpers.validateNumericTextLive(fs, updated.value, isChinese)
                                        }
                                    } else {
                                        null
                                    }
                                    draftStore.setValue(
                                        key = formKey,
                                        field = fi.field,
                                        value = updated,
                                        provenance = FormFieldProvenance.MANUAL,
                                        liveError = liveErr,
                                    )
                                },
                            )
                        }

                        FormLevelErrorBanner(
                            formNodeId = customFormNode.irNodeId,
                            messages = unmatchedErrors,
                        )

                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            TextButton(
                                onClick = {
                                    draftStore.clearLocalErrors(formKey)
                                    customExpanded = false
                                },
                            ) {
                                Text(stringResource(R.string.action_cancel))
                            }
                            Button(
                                onClick = {
                                    when (
                                        val res = HolmFormHelpers.validateQuickCustomDraft(
                                            draft = draftStore.draft(formKey),
                                            form = customForm,
                                            fields = fieldSpecs,
                                            nowMs = System.currentTimeMillis(),
                                            isChinese = isChinese,
                                        )
                                    ) {
                                        is FormValidationResult.Invalid -> {
                                            draftStore.setLocalErrors(formKey, res.errors)
                                        }
                                        is FormValidationResult.Valid -> {
                                            draftStore.clearLocalErrors(formKey)
                                            dispatchFormSubmission(
                                                callbacks = callbacks,
                                                draftStore = draftStore,
                                                formKey = formKey,
                                                form = customForm,
                                                fields = fieldSpecs,
                                                payload = res.payload,
                                                pendingAttachment = null,
                                                serverErrorsEmpty = effectiveServerErrors.isEmpty(),
                                                onCompleted = { ok ->
                                                    if (ok) {
                                                        customExpanded = false
                                                    }
                                                },
                                            )
                                        }
                                    }
                                },
                                modifier = Modifier.testTag("quick_action_custom_submit_${node.irNodeId}"),
                            ) {
                                Text(customForm.submitLabel ?: stringResource(R.string.form_submit_default))
                            }
                        }
                    }
                }
            }
        }
    }
}

// ============================================================================
// 2. Form Router (`COMPACT` | `INLINE_COMPOSER` | `NATURAL_DRAFT`)
// ============================================================================

@Composable
internal fun HolmFormRouter(
    nodes: List<FfiFlatResolvedNode>,
    node: FfiFlatResolvedNode,
    kind: FfiFlatNodeKind.Form,
    children: List<FfiFlatResolvedNode>,
    callbacks: ArenaCallbacks,
    serverFieldErrors: Map<String, String>,
    onFocusHeader: (() -> Unit)? = null,
    compactHeader: (@Composable () -> Unit)? = null,
    renderFallbackNode: @Composable (FfiFlatResolvedNode) -> Unit,
    modifier: Modifier = Modifier,
) {
    when (kind.presentation) {
        FfiFormPresentation.INLINE_COMPOSER -> HolmInlineComposer(
            node = node,
            kind = kind,
            children = children,
            callbacks = callbacks,
            serverFieldErrors = serverFieldErrors,
            onFocusHeader = onFocusHeader,
            renderFallbackNode = renderFallbackNode,
            modifier = modifier,
        )
        FfiFormPresentation.NATURAL_DRAFT -> HolmNaturalDraftCard(
            node = node,
            kind = kind,
            children = children,
            callbacks = callbacks,
            serverFieldErrors = serverFieldErrors,
            renderFallbackNode = renderFallbackNode,
            modifier = modifier,
        )
        FfiFormPresentation.COMPACT -> HolmCompactForm(
            nodes = nodes,
            node = node,
            kind = kind,
            children = children,
            callbacks = callbacks,
            serverFieldErrors = serverFieldErrors,
            compactHeader = compactHeader,
            renderFallbackNode = renderFallbackNode,
            modifier = modifier,
        )
    }
}

// ============================================================================
// 3. A10.8: CompactForm (`FfiFormPresentation.COMPACT`)
// ============================================================================

@Composable
internal fun HolmCompactForm(
    nodes: List<FfiFlatResolvedNode>,
    node: FfiFlatResolvedNode,
    kind: FfiFlatNodeKind.Form,
    children: List<FfiFlatResolvedNode>,
    callbacks: ArenaCallbacks,
    serverFieldErrors: Map<String, String>,
    compactHeader: (@Composable () -> Unit)? = null,
    renderFallbackNode: @Composable (FfiFlatResolvedNode) -> Unit,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    val reduceMotion = rememberHolmReducedMotion()
    val isChinese = remember { Locale.getDefault().language.startsWith("zh") }
    val draftStore = LocalFormDraftStore.current ?: callbacks.draftStore ?: remember { FormDraftStore() }
    val scope = rememberCoroutineScope()

    val formKey = remember(callbacks.activeViewId, node.irNodeId, kind.recordId) {
        FormDraftKey(
            viewId = callbacks.activeViewId,
            formNodeId = node.irNodeId,
            recordId = kind.recordId,
        )
    }
    val fieldSpecs = remember(children) { extractFieldSpecs(children) }
    val nowMs = remember(node.renderId) { System.currentTimeMillis() }

    LaunchedEffect(formKey, kind.initialValues, kind.fieldDefaults) {
        draftStore.hydrateIfNeeded(formKey, kind, fieldSpecs, nowMs)
    }

    val currentDraft = draftStore.draft(formKey)
    val currentSources = draftStore.sources(formKey)
    val localErrors = draftStore.localErrors(formKey)
    val estimationNotes = draftStore.estimationNotes(formKey)
    val quickAdjustments = draftStore.quickAdjustments(formKey)
    val lastBarSummary = draftStore.barSummary(formKey)
    val pendingAttachment = draftStore.pendingAttachment(formKey)
    val shimmerPulse = draftStore.shimmerPulse(formKey)
    val shimmerFields = shimmerPulse?.fields.orEmpty()

    LaunchedEffect(shimmerPulse?.token) {
        val pulse = shimmerPulse ?: return@LaunchedEffect
        delay(HolmReducedMotion.durationMillis(AI_GREEN_FLASH_DURATION_MS, reduceMotion).toLong())
        draftStore.clearShimmer(formKey, matchingToken = pulse.token)
    }

    var isCompletingEmpty by remember(formKey) { mutableStateOf(false) }

    val isDecisionJournalForm = kind.entity == DecisionFollowupLogic.ENTITY_ID &&
        (callbacks.islandId == null || callbacks.islandId == DecisionFollowupLogic.ISLAND_ID)
    var followupHorizonDays by remember(formKey) {
        mutableIntStateOf(if (kind.mode == FfiFormMode.CREATE) 14 else 0)
    }

    // Bottom-left contextual `✨ 补全剩余空项`: hidden when all fields are untouched/empty,
    // appears dynamically when >= 1 field is filled by user/AI AND >= 1 field is still empty,
    // disappears once all fields are filled (Item 99 A10.8 / E2E-6).
    val hasAnyFilled = fieldSpecs.any { spec ->
        HolmFormHelpers.isNonEmptyValue(currentDraft[spec.field]) &&
            currentSources[spec.field] != FormFieldProvenance.DEFAULT
    }
    val hasAnyEmpty = fieldSpecs.any { spec ->
        !HolmFormHelpers.isNonEmptyValue(currentDraft[spec.field])
    }
    val visibleNonDefault = remember(currentDraft, currentSources, kind.systemFields) {
        HolmFormHelpers.visibleNonDefaultValues(currentDraft, currentSources, kind.systemFields)
    }

    val effectiveServerErrors = resolveEffectiveServerErrors(
        formNodeId = node.irNodeId,
        callbacks = callbacks,
        serverFieldErrors = serverFieldErrors,
    )
    val unmatchedErrors = collectUnmatchedServerErrors(children, effectiveServerErrors)

    val shape = RoundedCornerShape(theme.cornerRadius)
    val focusManager = LocalFocusManager.current
    val keyboardController = LocalSoftwareKeyboardController.current

    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, shape)
            .dismissKeyboardNonConsuming {
                focusManager.clearFocus(force = false)
                keyboardController?.hide()
            }
            .padding(theme.cardPadding)
            .testTag("compact_form_${node.irNodeId}"),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // Item 101: form-level AI entry lives ONLY in this top header row.
        if (compactHeader != null) {
            compactHeader()
        } else {
            HolmModuleAiHeaderRow(
                title = AiEntryPolicy.focusLabel(kind, null, isChinese),
                onFocusHeader = callbacks.onFocusNode?.let { fn ->
                    { fn(node.irNodeId, null, AiEntryPolicy.focusLabel(kind, null, isChinese)) }
                },
            )
        }

        callbacks.smartFormFillProvider?.let { fillProvider ->
            SmartFormFillBar(
                entity = kind.entity,
                hasManualValue = hasAnyFilled,
                hasEmptyField = hasAnyEmpty,
                currentValues = visibleNonDefault,
                provider = fillProvider,
                lastSummary = lastBarSummary,
                onResult = { outcome, attachedImage ->
                    draftStore.applySmartFillOutcome(
                        key = formKey,
                        outcome = outcome,
                        attachedImage = attachedImage,
                        systemFields = kind.systemFields,
                    )
                },
                onUndo = {
                    draftStore.undoSmartFill(formKey)
                },
                isChinese = isChinese,
            )
        }

        children.forEach { child ->
            val fi = child.kind as? FfiFlatNodeKind.FieldInput
            val dial = child.kind as? FfiFlatNodeKind.TactileDial
            if (fi != null) {
                val fieldErr = localErrors[fi.field]
                    ?: effectiveServerErrors[child.irNodeId]
                    ?: effectiveServerErrors[fi.field]
                HolmFormFieldInputRow(
                    spec = fi,
                    value = currentDraft[fi.field],
                    error = fieldErr,
                    provenance = currentSources[fi.field],
                    showShimmer = fi.field in shimmerFields,
                    estimationNote = estimationNotes[fi.field],
                    quickAdjustments = quickAdjustments.filter { it.field == fi.field },
                    islandId = callbacks.islandId,
                    onValueChange = { updated ->
                        val liveErr = if (fi.fieldType == FfiFieldType.NUMBER && updated is FfiHolmValue.Text) {
                            fieldSpecs.firstOrNull { it.field == fi.field }?.let { fs ->
                                HolmFormHelpers.validateNumericTextLive(fs, updated.value, isChinese)
                            }
                        } else {
                            null
                        }
                        draftStore.setValue(
                            key = formKey,
                            field = fi.field,
                            value = updated,
                            provenance = FormFieldProvenance.MANUAL,
                            liveError = liveErr,
                        )
                    },
                )
            } else if (dial != null) {
                val existing = dial.field?.let { fieldName ->
                    when (val v = currentDraft[fieldName]) {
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
                    onFocusHeader = callbacks.onFocusNode?.let { fn ->
                        { fn(child.irNodeId, null, dial.label ?: dial.field.orEmpty()) }
                    },
                    onChange = { updated ->
                        dial.field?.let { fieldName ->
                            draftStore.setValue(
                                key = formKey,
                                field = fieldName,
                                value = FfiHolmValue.Float(updated),
                                provenance = FormFieldProvenance.MANUAL,
                            )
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
                renderFallbackNode(child)
            }
        }

        if (pendingAttachment != null) {
            SmartFormAttachmentStrip(
                image = pendingAttachment,
                isChinese = isChinese,
                onClear = { draftStore.setPendingAttachment(formKey, null) },
            )
        }

        if (isDecisionJournalForm) {
            Column(
                modifier = Modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    text = if (isChinese) "约定回访（到期在「自动任务」轻声问你）" else "Schedule check-in (via Routines)",
                    style = MaterialTheme.typography.labelMedium,
                    color = theme.textSecondary,
                )
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    DecisionFollowupLogic.HORIZON_OPTIONS_DAYS.forEach { days ->
                        val selected = followupHorizonDays == days
                        val chipLabel = DecisionFollowupLogic.horizonLabel(days, isChinese)
                        FilterChip(
                            selected = selected,
                            onClick = { followupHorizonDays = days },
                            modifier = Modifier
                                .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                                .semantics {
                                    contentDescription = if (isChinese) "约定回访：$chipLabel" else "Check-in: $chipLabel"
                                    stateDescription = if (selected) {
                                        if (isChinese) "已选中" else "Selected"
                                    } else {
                                        if (isChinese) "未选中" else "Not selected"
                                    }
                                },
                            label = { Text(chipLabel, maxLines = 1) },
                        )
                    }
                }
            }
        }

        FormLevelErrorBanner(
            formNodeId = node.irNodeId,
            messages = unmatchedErrors,
        )

        val fillProvider = callbacks.smartFormFillProvider

        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            if (fillProvider != null && hasAnyFilled && hasAnyEmpty) {
                val isDark = theme.bgCard.luminance() < 0.45f
                val greenTint = if (isDark) Color(0xFF4ADE80) else Color(0xFF16A34A)
                Surface(
                    shape = RoundedCornerShape(999.dp),
                    color = greenTint.copy(alpha = 0.12f),
                    border = BorderStroke(1.dp, greenTint.copy(alpha = 0.38f)),
                    modifier = Modifier
                        .sizeIn(minHeight = 44.dp)
                        .clickable(enabled = !isCompletingEmpty) {
                            isCompletingEmpty = true
                            val contextHint = visibleNonDefault.values
                                .map { HolmFormHelpers.valueAsText(it) }
                                .filter { it.isNotBlank() }
                                .joinToString(" ")
                            scope.launch {
                                val outcome = runCatching {
                                    fillProvider.fill(
                                        kind.entity,
                                        FfiSmartFormMode.COMPLETE_EMPTY,
                                        contextHint,
                                        visibleNonDefault,
                                        null,
                                    )
                                }.getOrNull()
                                isCompletingEmpty = false
                                if (outcome != null) {
                                    draftStore.applySmartFillOutcome(
                                        key = formKey,
                                        outcome = outcome,
                                        attachedImage = null,
                                        systemFields = kind.systemFields,
                                    )
                                }
                            }
                        }
                        .testTag("compact_form_complete_empty_${node.irNodeId}"),
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(5.dp),
                    ) {
                        if (isCompletingEmpty) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(14.dp),
                                strokeWidth = 2.dp,
                                color = greenTint,
                            )
                        } else {
                            Icon(
                                imageVector = Icons.Rounded.AutoAwesome,
                                contentDescription = null,
                                tint = greenTint,
                                modifier = Modifier.size(15.dp),
                            )
                        }
                        Text(
                            text = if (isChinese) "补全剩余空项" else "Complete empty",
                            style = MaterialTheme.typography.labelMedium.copy(fontWeight = FontWeight.SemiBold),
                            color = greenTint,
                            maxLines = 1,
                        )
                    }
                }
            }

            Button(
                onClick = {
                    when (
                        val result = HolmFormHelpers.validateFormDraft(
                            draft = draftStore.draft(formKey),
                            form = kind,
                            fields = fieldSpecs,
                            nowMs = System.currentTimeMillis(),
                            isChinese = isChinese,
                        )
                    ) {
                        is FormValidationResult.Invalid -> {
                            draftStore.setLocalErrors(formKey, result.errors)
                        }
                        is FormValidationResult.Valid -> {
                            draftStore.clearLocalErrors(formKey)
                            if (isDecisionJournalForm) {
                                callbacks.onDecisionFollowupSelected?.invoke(followupHorizonDays)
                            }
                            dispatchFormSubmission(
                                callbacks = callbacks,
                                draftStore = draftStore,
                                formKey = formKey,
                                form = kind,
                                fields = fieldSpecs,
                                payload = result.payload,
                                pendingAttachment = pendingAttachment,
                                serverErrorsEmpty = effectiveServerErrors.isEmpty(),
                            )
                        }
                    }
                },
                modifier = Modifier
                    .weight(1f)
                    .sizeIn(minHeight = 48.dp)
                    .testTag("compact_form_submit_${node.irNodeId}"),
            ) {
                Text(kind.submitLabel ?: stringResource(R.string.form_submit_default))
            }
        }
    }
}

// ============================================================================
// 4. A11.1: InlineComposer (`FfiFormPresentation.INLINE_COMPOSER`)
// ============================================================================

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun HolmInlineComposer(
    node: FfiFlatResolvedNode,
    kind: FfiFlatNodeKind.Form,
    children: List<FfiFlatResolvedNode>,
    callbacks: ArenaCallbacks,
    serverFieldErrors: Map<String, String>,
    onFocusHeader: (() -> Unit)? = null,
    renderFallbackNode: @Composable (FfiFlatResolvedNode) -> Unit,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    val reduceMotion = rememberHolmReducedMotion()
    val isChinese = remember { Locale.getDefault().language.startsWith("zh") }
    val draftStore = LocalFormDraftStore.current ?: callbacks.draftStore ?: remember { FormDraftStore() }
    val scope = rememberCoroutineScope()

    val formKey = remember(callbacks.activeViewId, node.irNodeId, kind.recordId) {
        FormDraftKey(
            viewId = callbacks.activeViewId,
            formNodeId = node.irNodeId,
            recordId = kind.recordId,
        )
    }
    val fieldSpecs = remember(children) { extractFieldSpecs(children) }
    val nowMs = remember(node.renderId) { System.currentTimeMillis() }

    LaunchedEffect(formKey, kind.initialValues, kind.fieldDefaults) {
        draftStore.hydrateIfNeeded(formKey, kind, fieldSpecs, nowMs)
    }

    val isExpanded = draftStore.isComposerExpanded(formKey, defaultExpanded = !kind.collapsible)
    val currentDraft = draftStore.draft(formKey)
    val currentSources = draftStore.sources(formKey)
    val localErrors = draftStore.localErrors(formKey)
    val shimmerPulse = draftStore.shimmerPulse(formKey)
    val shimmerFields = shimmerPulse?.fields.orEmpty()
    var isAiAssisting by remember(formKey) { mutableStateOf(false) }
    var composerBannerError by remember(formKey) { mutableStateOf<String?>(null) }

    LaunchedEffect(shimmerPulse?.token) {
        val pulse = shimmerPulse ?: return@LaunchedEffect
        delay(HolmReducedMotion.durationMillis(AI_GREEN_FLASH_DURATION_MS, reduceMotion).toLong())
        draftStore.clearShimmer(formKey, matchingToken = pulse.token)
    }

    if (kind.collapsible && !isExpanded) {
        val triggerText = kind.triggerLabel?.takeIf { it.isNotBlank() }
            ?: if (isChinese) "+ 新增内容" else "+ Write New"
        val isDark = theme.bgCard.luminance() < 0.45f
        val paperBg = if (isDark) theme.bgCard else Color(0xFFFCFBF8)
        val paperBorder = if (isDark) theme.border else Color(0xFFDFCBB7)
        Surface(
            modifier = modifier
                .fillMaxWidth()
                .clickable { draftStore.setComposerExpanded(formKey, true) }
                .testTag("inline_composer_trigger_${node.irNodeId}"),
            shape = RoundedCornerShape(14.dp),
            color = paperBg,
            border = BorderStroke(1.dp, paperBorder),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 14.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = triggerText,
                    style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.SemiBold),
                    color = theme.accent,
                )
                HolmHeaderAiFocusWrapper(
                    onFocusHeader = callbacks.onFocusNode?.let { fn ->
                        { fn(node.irNodeId, null, triggerText) }
                    },
                ) {
                    Text(
                        text = if (isChinese) "展开写作卡" else "Write inline",
                        style = MaterialTheme.typography.labelSmall,
                        color = theme.textSecondary,
                    )
                }
            }
        }
        return
    }

    // Partition children into Title, Body, Meta (Enum / role == META), and any extra inputs.
    val titleChild = remember(children) {
        children.firstOrNull { (it.kind as? FfiFlatNodeKind.FieldInput)?.role == FfiFieldInputRole.TITLE }
            ?: children.firstOrNull {
                val fi = it.kind as? FfiFlatNodeKind.FieldInput
                fi != null && fi.fieldType == FfiFieldType.TEXT &&
                    (fi.field == "title" || fi.field == "name")
            }
    }
    val bodyChild = remember(children, titleChild) {
        children.firstOrNull {
            it !== titleChild && (
                (it.kind as? FfiFlatNodeKind.FieldInput)?.role == FfiFieldInputRole.BODY ||
                    (it.kind as? FfiFlatNodeKind.FieldInput)?.inputStyle == FfiFieldInputStyle.MULTILINE
                )
        }
    }
    val metaChildren = remember(children, titleChild, bodyChild) {
        children.filter {
            it !== titleChild && it !== bodyChild && (
                (it.kind as? FfiFlatNodeKind.FieldInput)?.role == FfiFieldInputRole.META ||
                    (it.kind as? FfiFlatNodeKind.FieldInput)?.fieldType == FfiFieldType.ENUM
                )
        }
    }
    val otherChildren = remember(children, titleChild, bodyChild, metaChildren) {
        val metaSet = metaChildren.toSet()
        children.filter { it !== titleChild && it !== bodyChild && it !in metaSet }
    }

    val titleSpec = titleChild?.kind as? FfiFlatNodeKind.FieldInput
    val bodySpec = bodyChild?.kind as? FfiFlatNodeKind.FieldInput
    val titleText = titleSpec?.let { HolmFormHelpers.valueAsText(currentDraft[it.field]) }.orEmpty()
    val bodyText = bodySpec?.let { HolmFormHelpers.valueAsText(currentDraft[it.field]) }.orEmpty()

    val effectiveServerErrors = resolveEffectiveServerErrors(
        formNodeId = node.irNodeId,
        callbacks = callbacks,
        serverFieldErrors = serverFieldErrors,
    )
    val unmatchedServerErrors = collectUnmatchedServerErrors(children, effectiveServerErrors)

    fun submitComposer() {
        composerBannerError = null
        val workingDraft = LinkedHashMap(draftStore.draft(formKey))
        val trimmedTitle = titleSpec?.let { HolmFormHelpers.valueAsText(workingDraft[it.field]).trim() }.orEmpty()
        val trimmedBody = bodySpec?.let { HolmFormHelpers.valueAsText(workingDraft[it.field]).trim() }.orEmpty()

        if (titleSpec != null && bodySpec != null && trimmedTitle.isEmpty() && trimmedBody.isEmpty()) {
            composerBannerError = if (isChinese) "请先填写标题或正文内容" else "Please enter a title or body text"
            return
        }

        // A11.1 / E2E-3: If title is omitted and body is non-empty, derive first 14 chars of body!
        if (titleSpec != null && trimmedTitle.isEmpty() && trimmedBody.isNotEmpty()) {
            val autoTitle = HolmFormHelpers.deriveTitleFromBody(trimmedBody, maxCodePoints = 14)
            if (autoTitle.isNotEmpty()) {
                val autoVal = FfiHolmValue.Text(autoTitle)
                workingDraft[titleSpec.field] = autoVal
                draftStore.setValue(
                    key = formKey,
                    field = titleSpec.field,
                    value = autoVal,
                    provenance = FormFieldProvenance.ESTIMATED,
                )
            }
        }

        when (
            val result = HolmFormHelpers.validateFormDraft(
                draft = workingDraft,
                form = kind,
                fields = fieldSpecs,
                nowMs = System.currentTimeMillis(),
                isChinese = isChinese,
            )
        ) {
            is FormValidationResult.Invalid -> {
                draftStore.setLocalErrors(formKey, result.errors)
            }
            is FormValidationResult.Valid -> {
                draftStore.clearLocalErrors(formKey)
                composerBannerError = null
                dispatchFormSubmission(
                    callbacks = callbacks,
                    draftStore = draftStore,
                    formKey = formKey,
                    form = kind,
                    fields = fieldSpecs,
                    payload = result.payload,
                    pendingAttachment = null,
                    serverErrorsEmpty = effectiveServerErrors.isEmpty(),
                    onCompleted = { ok ->
                        if (ok && kind.collapsible) {
                            draftStore.setComposerExpanded(formKey, false)
                        }
                    },
                )
            }
        }
    }

    val isDark = theme.bgCard.luminance() < 0.45f
    val paperBg = if (isDark) theme.bgCard else Color(0xFFFCFBF8)
    val paperBorder = if (isDark) theme.border else Color(0xFFDFCBB7)

    Surface(
        modifier = modifier
            .fillMaxWidth()
            .onPreviewKeyEvent { keyEvent ->
                if (keyEvent.type == KeyEventType.KeyDown) {
                    when {
                        keyEvent.key == Key.Enter && (keyEvent.isMetaPressed || keyEvent.isCtrlPressed) -> {
                            submitComposer()
                            true
                        }
                        keyEvent.key == Key.Escape && kind.collapsible -> {
                            composerBannerError = null
                            draftStore.clearLocalErrors(formKey)
                            draftStore.setComposerExpanded(formKey, false)
                            true
                        }
                        else -> false
                    }
                } else {
                    false
                }
            }
            .testTag("inline_composer_card_${node.irNodeId}"),
        shape = RoundedCornerShape(16.dp),
        color = paperBg,
        border = BorderStroke(1.dp, paperBorder),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            // Optional header with AI focus + collapse toggle
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                HolmModuleAiHeaderRow(
                    title = kind.triggerLabel?.removePrefix("+")?.trim()?.takeIf { it.isNotBlank() }
                        ?: AiEntryPolicy.focusLabel(kind, null, isChinese),
                    onFocusHeader = onFocusHeader ?: callbacks.onFocusNode?.let { fn ->
                        { fn(node.irNodeId, null, AiEntryPolicy.focusLabel(kind, null, isChinese)) }
                    },
                    modifier = Modifier.weight(1f),
                )
                if (kind.collapsible) {
                    TextButton(
                        onClick = {
                            composerBannerError = null
                            draftStore.clearLocalErrors(formKey)
                            draftStore.setComposerExpanded(formKey, false)
                        },
                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp),
                    ) {
                        Text(
                            text = if (isChinese) "收起" else "Collapse",
                            style = MaterialTheme.typography.labelMedium,
                            color = theme.textSecondary,
                        )
                    }
                }
            }

            // Borderless large Title input
            if (titleChild != null && titleSpec != null) {
                val titleShimmer = titleSpec.field in shimmerFields
                val titleErr = localErrors[titleSpec.field]
                    ?: effectiveServerErrors[titleChild.irNodeId]
                    ?: effectiveServerErrors[titleSpec.field]
                SoftGreenHighlightBox(
                    active = titleShimmer,
                    fieldName = titleSpec.field,
                    reduceMotion = reduceMotion,
                ) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 4.dp, vertical = 4.dp),
                        verticalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        Box(contentAlignment = Alignment.CenterStart) {
                            if (titleText.isEmpty()) {
                                Text(
                                    text = titleSpec.placeholder ?: titleSpec.label,
                                    style = MaterialTheme.typography.titleLarge.copy(fontWeight = FontWeight.SemiBold),
                                    color = theme.textSecondary.copy(alpha = 0.65f),
                                )
                            }
                            BasicTextField(
                                value = titleText,
                                onValueChange = { updated ->
                                    composerBannerError = null
                                    draftStore.setValue(
                                        key = formKey,
                                        field = titleSpec.field,
                                        value = FfiHolmValue.Text(updated),
                                        provenance = FormFieldProvenance.MANUAL,
                                    )
                                },
                                singleLine = true,
                                textStyle = MaterialTheme.typography.titleLarge.copy(
                                    fontWeight = FontWeight.SemiBold,
                                    color = theme.textPrimary,
                                ),
                                cursorBrush = SolidColor(theme.accent),
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .testTag("inline_composer_title_${node.irNodeId}"),
                            )
                        }
                        if (!titleErr.isNullOrBlank()) {
                            Text(
                                text = titleErr,
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.error,
                            )
                        }
                    }
                }
            }

            // Borderless auto-growing multiline Body input
            if (bodyChild != null && bodySpec != null) {
                val bodyShimmer = bodySpec.field in shimmerFields
                val bodyErr = localErrors[bodySpec.field]
                    ?: effectiveServerErrors[bodyChild.irNodeId]
                    ?: effectiveServerErrors[bodySpec.field]
                SoftGreenHighlightBox(
                    active = bodyShimmer,
                    fieldName = bodySpec.field,
                    reduceMotion = reduceMotion,
                ) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 4.dp, vertical = 4.dp),
                        verticalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .heightIn(min = 84.dp),
                            contentAlignment = Alignment.TopStart,
                        ) {
                            if (bodyText.isEmpty()) {
                                Text(
                                    text = bodySpec.placeholder ?: bodySpec.label,
                                    style = MaterialTheme.typography.bodyLarge,
                                    color = theme.textSecondary.copy(alpha = 0.65f),
                                )
                            }
                            BasicTextField(
                                value = bodyText,
                                onValueChange = { updated ->
                                    composerBannerError = null
                                    draftStore.setValue(
                                        key = formKey,
                                        field = bodySpec.field,
                                        value = FfiHolmValue.Text(updated),
                                        provenance = FormFieldProvenance.MANUAL,
                                    )
                                },
                                minLines = 3,
                                maxLines = 10,
                                textStyle = MaterialTheme.typography.bodyLarge.copy(color = theme.textPrimary),
                                cursorBrush = SolidColor(theme.accent),
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .heightIn(min = 84.dp)
                                    .testTag("inline_composer_body_${node.irNodeId}"),
                            )
                        }
                        if (!bodyErr.isNullOrBlank()) {
                            Text(
                                text = bodyErr,
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.error,
                            )
                        }
                    }
                }
            }

            // Any additional non-meta fields
            otherChildren.forEach { extra ->
                val fi = extra.kind as? FfiFlatNodeKind.FieldInput
                if (fi != null) {
                    val fieldErr = localErrors[fi.field]
                        ?: effectiveServerErrors[extra.irNodeId]
                        ?: effectiveServerErrors[fi.field]
                    HolmFormFieldInputRow(
                        spec = fi,
                        value = currentDraft[fi.field],
                        error = fieldErr,
                        provenance = currentSources[fi.field],
                        showShimmer = fi.field in shimmerFields,
                        islandId = callbacks.islandId,
                        onValueChange = { updated ->
                            draftStore.setValue(
                                key = formKey,
                                field = fi.field,
                                value = updated,
                                provenance = FormFieldProvenance.MANUAL,
                            )
                        },
                    )
                } else {
                    renderFallbackNode(extra)
                }
            }

            // Thin divider + Metadata pills / segmented controls
            if (metaChildren.isNotEmpty()) {
                HorizontalDivider(color = paperBorder.copy(alpha = 0.65f))
                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    metaChildren.forEach { metaNode ->
                        val fi = metaNode.kind as? FfiFlatNodeKind.FieldInput ?: return@forEach
                        val fieldErr = localErrors[fi.field]
                            ?: effectiveServerErrors[metaNode.irNodeId]
                            ?: effectiveServerErrors[fi.field]
                        HolmFormFieldInputRow(
                            spec = fi,
                            value = currentDraft[fi.field],
                            error = fieldErr,
                            provenance = currentSources[fi.field],
                            showShimmer = fi.field in shimmerFields,
                            islandId = callbacks.islandId,
                            showRequiredAsterisk = false,
                            onValueChange = { updated ->
                                draftStore.setValue(
                                    key = formKey,
                                    field = fi.field,
                                    value = updated,
                                    provenance = FormFieldProvenance.MANUAL,
                                )
                            },
                        )
                    }
                }
            }

            val bannerMessages = buildList {
                composerBannerError?.let { add(it) }
                addAll(unmatchedServerErrors)
            }
            FormLevelErrorBanner(
                formNodeId = node.irNodeId,
                messages = bannerMessages,
            )

            // Footer: left `✨ 帮我起标题与分类`, right `取消` + primary Submit
            HorizontalDivider(color = paperBorder.copy(alpha = 0.45f))
            FlowRow(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                val fillProvider = callbacks.smartFormFillProvider
                if (fillProvider != null) {
                    val aiLabel = kind.aiAssistLabel?.takeIf { it.isNotBlank() }
                        ?: if (isChinese) "帮我起标题与分类" else "Suggest Title & Category"
                    val aiSourceText = bodyText.ifBlank { titleText }.trim()
                    val greenTint = if (isDark) Color(0xFF4ADE80) else Color(0xFF16A34A)
                    Surface(
                        shape = RoundedCornerShape(999.dp),
                        color = greenTint.copy(alpha = 0.12f),
                        border = BorderStroke(1.dp, greenTint.copy(alpha = 0.36f)),
                        modifier = Modifier
                            .clip(RoundedCornerShape(999.dp))
                            .clickable(enabled = aiSourceText.isNotEmpty() && !isAiAssisting) {
                                isAiAssisting = true
                                val visibleNonDefault = HolmFormHelpers.visibleNonDefaultValues(
                                    draft = draftStore.draft(formKey),
                                    sources = draftStore.sources(formKey),
                                    systemFields = kind.systemFields,
                                )
                                scope.launch {
                                    val outcome = runCatching {
                                        fillProvider.fill(
                                            kind.entity,
                                            FfiSmartFormMode.COMPLETE_EMPTY,
                                            aiSourceText,
                                            visibleNonDefault,
                                            null,
                                        )
                                    }.getOrNull()
                                    isAiAssisting = false
                                    if (outcome != null) {
                                        draftStore.applySmartFillOutcome(
                                            key = formKey,
                                            outcome = outcome,
                                            attachedImage = null,
                                            systemFields = kind.systemFields,
                                        )
                                    }
                                }
                            }
                            .testTag("inline_composer_ai_assist_${node.irNodeId}"),
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(5.dp),
                        ) {
                            if (isAiAssisting) {
                                CircularProgressIndicator(
                                    modifier = Modifier.size(14.dp),
                                    strokeWidth = 2.dp,
                                    color = greenTint,
                                )
                            } else {
                                Icon(
                                    imageVector = Icons.Rounded.AutoAwesome,
                                    contentDescription = null,
                                    tint = greenTint,
                                    modifier = Modifier.size(15.dp),
                                )
                            }
                            Text(
                                text = aiLabel,
                                style = MaterialTheme.typography.labelMedium.copy(fontWeight = FontWeight.SemiBold),
                                color = if (aiSourceText.isNotEmpty()) greenTint else theme.textSecondary,
                            )
                        }
                    }
                } else {
                    Spacer(Modifier.width(1.dp))
                }

                Row(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    TextButton(
                        onClick = {
                            composerBannerError = null
                            draftStore.clearLocalErrors(formKey)
                            if (kind.collapsible) {
                                draftStore.setComposerExpanded(formKey, false)
                            } else {
                                draftStore.clearDraft(formKey)
                                draftStore.hydrateIfNeeded(formKey, kind, fieldSpecs, System.currentTimeMillis())
                            }
                        },
                        modifier = Modifier.testTag("inline_composer_cancel_${node.irNodeId}"),
                    ) {
                        Text(stringResource(R.string.action_cancel))
                    }
                    Button(
                        onClick = ::submitComposer,
                        modifier = Modifier.testTag("inline_composer_submit_${node.irNodeId}"),
                    ) {
                        Text(kind.submitLabel ?: stringResource(R.string.form_submit_default))
                    }
                }
            }
        }
    }
}

// ============================================================================
// 5. A11.2: PromptStarter (`FfiFlatNodeKind.EmptyState` when `unfilteredTotalCount == 0`)
// ============================================================================

@Composable
internal fun HolmPromptStarter(
    node: FfiFlatResolvedNode,
    kind: FfiFlatNodeKind.EmptyState,
    callbacks: ArenaCallbacks,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    val isChinese = remember { Locale.getDefault().language.startsWith("zh") }
    val draftStore = LocalFormDraftStore.current ?: callbacks.draftStore ?: remember { FormDraftStore() }

    val prompts = kind.starterPrompts
    var batchStart by remember(node.irNodeId, prompts.size) { mutableIntStateOf(0) }
    val visiblePrompts = remember(prompts, batchStart) {
        if (prompts.size <= 3) {
            prompts
        } else {
            (0 until 3).map { offset -> prompts[(batchStart + offset) % prompts.size] }
        }
    }

    val isDark = theme.bgCard.luminance() < 0.45f
    val containerBg = if (isDark) theme.bgCard.copy(alpha = 0.6f) else Color(0xFFFAF8F4)
    val dashedColor = if (isDark) theme.border else Color(0xFFDFD7CB)

    fun handleCardTap(item: FfiPromptStarterItem) {
        val targetId = item.targetFormId?.takeIf { it.isNotBlank() }
        if (targetId != null) {
            val prefill = HolmFormHelpers.parsePromptStarterPrefillJson(item.prefillJson)
            draftStore.applyPromptStarterPrefill(
                viewId = callbacks.activeViewId,
                targetFormId = targetId,
                prefillValues = prefill,
            )
        } else if (kind.action != null) {
            callbacks.onAction(kind.action, emptyMap())
        }
    }

    Box(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .background(containerBg)
            .dashedRoundedBorder(color = dashedColor, cornerRadius = 16.dp, strokeWidth = 1.5.dp)
            .padding(16.dp)
            .testTag("prompt_starter_container_${node.irNodeId}"),
    ) {
        Column(
            modifier = Modifier.fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.AutoAwesome,
                            contentDescription = null,
                            tint = theme.accent,
                            modifier = Modifier.size(18.dp),
                        )
                        Text(
                            text = kind.title,
                            style = MaterialTheme.typography.titleMedium.copy(fontWeight = FontWeight.SemiBold),
                            color = theme.textPrimary,
                        )
                    }
                    if (!kind.subtitle.isNullOrBlank()) {
                        Text(
                            text = kind.subtitle,
                            style = MaterialTheme.typography.bodySmall,
                            color = theme.textSecondary,
                        )
                    }
                }

                if (prompts.size > 3) {
                    TextButton(
                        onClick = { batchStart = (batchStart + 3) % prompts.size },
                        modifier = Modifier.testTag("prompt_starter_shuffle_${node.irNodeId}"),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Refresh,
                            contentDescription = null,
                            modifier = Modifier.size(16.dp),
                        )
                        Spacer(Modifier.width(4.dp))
                        Text(
                            text = if (isChinese) "换一批灵感" else "More ideas",
                            style = MaterialTheme.typography.labelMedium,
                        )
                    }
                }
            }

            BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
                if (maxWidth >= 560.dp) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        visiblePrompts.forEach { item ->
                            PromptStarterScenarioCard(
                                item = item,
                                onClick = { handleCardTap(item) },
                                modifier = Modifier.weight(1f),
                            )
                        }
                    }
                } else {
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        visiblePrompts.forEach { item ->
                            PromptStarterScenarioCard(
                                item = item,
                                onClick = { handleCardTap(item) },
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun PromptStarterScenarioCard(
    item: FfiPromptStarterItem,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    Surface(
        modifier = modifier
            .clip(RoundedCornerShape(12.dp))
            .clickable(onClick = onClick)
            .testTag("prompt_starter_card_${item.id}"),
        shape = RoundedCornerShape(12.dp),
        color = theme.bgCard,
        border = BorderStroke(1.dp, theme.border),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            if (!item.badge.isNullOrBlank()) {
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(999.dp))
                        .background(theme.accent.copy(alpha = 0.12f))
                        .padding(horizontal = 8.dp, vertical = 2.dp),
                ) {
                    Text(
                        text = item.badge!!,
                        style = MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.SemiBold),
                        color = theme.accent,
                    )
                }
            }
            Text(
                text = item.title,
                style = MaterialTheme.typography.bodyLarge.copy(fontWeight = FontWeight.SemiBold),
                color = theme.textPrimary,
            )
            if (!item.hint.isNullOrBlank()) {
                Text(
                    text = item.hint!!,
                    style = MaterialTheme.typography.bodySmall,
                    color = theme.textSecondary,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

// ============================================================================
// 6. A11.3: NaturalDraftCard (`FfiFormPresentation.NATURAL_DRAFT`)
// ============================================================================

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun HolmNaturalDraftCard(
    node: FfiFlatResolvedNode,
    kind: FfiFlatNodeKind.Form,
    children: List<FfiFlatResolvedNode>,
    callbacks: ArenaCallbacks,
    serverFieldErrors: Map<String, String>,
    renderFallbackNode: @Composable (FfiFlatResolvedNode) -> Unit,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    val reduceMotion = rememberHolmReducedMotion()
    val isChinese = remember { Locale.getDefault().language.startsWith("zh") }
    val draftStore = LocalFormDraftStore.current ?: callbacks.draftStore ?: remember { FormDraftStore() }
    val scope = rememberCoroutineScope()

    val formKey = remember(callbacks.activeViewId, node.irNodeId, kind.recordId) {
        FormDraftKey(
            viewId = callbacks.activeViewId,
            formNodeId = node.irNodeId,
            recordId = kind.recordId,
        )
    }
    val fieldSpecs = remember(children) { extractFieldSpecs(children) }
    val nowMs = remember(node.renderId) { System.currentTimeMillis() }

    LaunchedEffect(formKey, kind.initialValues, kind.fieldDefaults) {
        draftStore.hydrateIfNeeded(formKey, kind, fieldSpecs, nowMs)
    }

    val naturalText = draftStore.naturalInputText(formKey)
    val isPreviewOpen = draftStore.isNaturalPreviewOpen(formKey)
    val currentDraft = draftStore.draft(formKey)
    val currentSources = draftStore.sources(formKey)
    val localErrors = draftStore.localErrors(formKey)
    val estimationNotes = draftStore.estimationNotes(formKey)
    val quickAdjustments = draftStore.quickAdjustments(formKey)
    val shimmerPulse = draftStore.shimmerPulse(formKey)
    val shimmerFields = shimmerPulse?.fields.orEmpty()
    val isOfflinePreview = draftStore.barSummary(formKey)?.isOfflineFallback == true
    var isParsing by remember(formKey) { mutableStateOf(false) }

    LaunchedEffect(shimmerPulse?.token) {
        val pulse = shimmerPulse ?: return@LaunchedEffect
        delay(HolmReducedMotion.durationMillis(AI_GREEN_FLASH_DURATION_MS, reduceMotion).toLong())
        draftStore.clearShimmer(formKey, matchingToken = pulse.token)
    }

    fun triggerParse(rawInput: String) {
        val cleaned = rawInput.trim()
        if (cleaned.isEmpty() || isParsing) return
        // Reset base draft to fresh defaults before applying natural parse so default enums
        // (`餐饮`, `clean`, etc.) are always tagged `DEFAULT` and cleanly overwritten!
        val (freshDraft, freshSources) = HolmFormHelpers.buildInitialFormDraftWithSources(
            form = kind,
            fields = fieldSpecs,
            nowMs = System.currentTimeMillis(),
        )
        draftStore.replaceDraftAndSources(formKey, freshDraft, freshSources)
        draftStore.clearLocalErrors(formKey)

        val provider = callbacks.smartFormFillProvider
        if (provider == null) {
            val fallbackFields = LinkedHashMap<String, FfiHolmValue>()
            val firstText = fieldSpecs.firstOrNull { it.fieldType == FfiFieldType.TEXT }
            val firstNum = fieldSpecs.firstOrNull { it.fieldType == FfiFieldType.NUMBER }
            val parsedAmt = HolmFormHelpers.parsePositiveAmountFromChineseOrArabic(cleaned)
                ?: Regex("\\d+(?:\\.\\d+)?").find(cleaned)?.value?.toDoubleOrNull()
            if (firstNum != null && parsedAmt != null && parsedAmt > 0.0) {
                fallbackFields[firstNum.field] = if (parsedAmt % 1.0 == 0.0) {
                    FfiHolmValue.Int(parsedAmt.toLong())
                } else {
                    FfiHolmValue.Float(parsedAmt)
                }
            }
            if (firstText != null) {
                fallbackFields[firstText.field] = FfiHolmValue.Text(cleaned)
            }
            draftStore.applySmartFillOutcome(
                key = formKey,
                outcome = SmartFormFillOutcome(
                    fields = fallbackFields,
                    sources = fallbackFields.keys.associateWith { FormFieldProvenance.EXTRACTED },
                    estimationNotes = emptyMap(),
                    quickAdjustments = emptyList(),
                    diagnostics = emptyList(),
                    isOfflineFallback = true,
                ),
                attachedImage = null,
                systemFields = kind.systemFields,
            )
            draftStore.setNaturalPreviewOpen(formKey, true)
            return
        }

        isParsing = true
        scope.launch {
            val outcome = runCatching {
                provider.fill(
                    kind.entity,
                    FfiSmartFormMode.FROM_TEXT,
                    cleaned,
                    emptyMap(),
                    null,
                )
            }.getOrNull()
            isParsing = false
            if (outcome != null) {
                draftStore.applySmartFillOutcome(
                    key = formKey,
                    outcome = outcome,
                    attachedImage = null,
                    systemFields = kind.systemFields,
                )
            }
            draftStore.setNaturalPreviewOpen(formKey, true)
        }
    }

    val effectiveServerErrors = resolveEffectiveServerErrors(
        formNodeId = node.irNodeId,
        callbacks = callbacks,
        serverFieldErrors = serverFieldErrors,
    )
    val unmatchedErrors = collectUnmatchedServerErrors(children, effectiveServerErrors)

    Column(
        modifier = modifier
            .fillMaxWidth()
            .testTag("natural_draft_container_${node.irNodeId}"),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(theme.cornerRadius),
            color = theme.bgCard,
            border = BorderStroke(theme.borderWidth, theme.border),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(10.dp))
                        .background(theme.bgSurface)
                        .border(1.dp, theme.border, RoundedCornerShape(10.dp))
                        .padding(horizontal = 10.dp, vertical = 7.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.AutoAwesome,
                        contentDescription = null,
                        tint = theme.accent,
                        modifier = Modifier.size(16.dp),
                    )
                    Box(
                        modifier = Modifier
                            .weight(1f)
                            .padding(vertical = 2.dp),
                        contentAlignment = Alignment.CenterStart,
                    ) {
                        if (naturalText.isEmpty()) {
                            Text(
                                text = kind.aiAssistLabel?.takeIf { it.isNotBlank() }
                                    ?: if (isChinese) "一句话快记，回车解析…" else "Type a quick note…",
                                style = MaterialTheme.typography.bodyMedium,
                                color = theme.textSecondary,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        BasicTextField(
                            value = naturalText,
                            onValueChange = { draftStore.setNaturalInputText(formKey, it) },
                            singleLine = true,
                            textStyle = MaterialTheme.typography.bodyMedium.copy(color = theme.textPrimary),
                            cursorBrush = SolidColor(theme.accent),
                            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                            keyboardActions = KeyboardActions(
                                onDone = { triggerParse(naturalText) },
                            ),
                            modifier = Modifier
                                .fillMaxWidth()
                                .testTag("natural_draft_input_${node.irNodeId}"),
                        )
                    }

                    if (isParsing) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(16.dp),
                            strokeWidth = 2.dp,
                            color = theme.accent,
                        )
                    } else {
                        Text(
                            text = if (isChinese) "解析预览" else "Preview",
                            style = MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.SemiBold),
                            color = if (naturalText.isNotBlank()) theme.accent else theme.textSecondary,
                            modifier = Modifier
                                .clip(RoundedCornerShape(8.dp))
                                .clickable(enabled = naturalText.isNotBlank()) {
                                    triggerParse(naturalText)
                                }
                                .padding(horizontal = 8.dp, vertical = 4.dp)
                                .testTag("natural_draft_parse_${node.irNodeId}"),
                        )
                    }
                }

                if (kind.samplePrompts.isNotEmpty()) {
                    FlowRow(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        kind.samplePrompts.forEachIndexed { idx, prompt ->
                            Surface(
                                shape = RoundedCornerShape(999.dp),
                                color = theme.bgSurface,
                                border = BorderStroke(1.dp, theme.border),
                                modifier = Modifier
                                    .clip(RoundedCornerShape(999.dp))
                                    .clickable(enabled = !isParsing) {
                                        draftStore.setNaturalInputText(formKey, prompt)
                                        triggerParse(prompt)
                                    }
                                    .testTag("natural_draft_sample_${node.irNodeId}_$idx"),
                            ) {
                                Text(
                                    text = prompt,
                                    style = MaterialTheme.typography.labelSmall,
                                    color = theme.textSecondary,
                                    modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
                                )
                            }
                        }
                    }
                }
            }
        }

        AnimatedVisibility(visible = isPreviewOpen) {
            val isDark = theme.bgCard.luminance() < 0.45f
            val warmBg = if (isDark) theme.bgCard else Color(0xFFFFFAF5)
            val warmBorder = if (isDark) theme.accent.copy(alpha = 0.65f) else Color(0xFFF4B37E)
            Surface(
                modifier = Modifier
                    .fillMaxWidth()
                    .testTag("natural_draft_preview_${node.irNodeId}"),
                shape = RoundedCornerShape(16.dp),
                color = warmBg,
                border = BorderStroke(2.dp, warmBorder),
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.AutoAwesome,
                                contentDescription = null,
                                tint = theme.accent,
                                modifier = Modifier.size(16.dp),
                            )
                            Text(
                                text = if (isChinese) "AI 预览确认卡 · 可直接微调" else "AI Draft Preview · Editable",
                                style = MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.SemiBold),
                                color = theme.accent,
                            )
                        }
                        if (isOfflinePreview) {
                            Text(
                                text = if (isChinese) "离线解析" else "Offline",
                                style = MaterialTheme.typography.labelSmall,
                                color = theme.textSecondary,
                            )
                        }
                    }

                    children.forEach { child ->
                        val fi = child.kind as? FfiFlatNodeKind.FieldInput
                        if (fi != null) {
                            val fieldErr = localErrors[fi.field]
                                ?: effectiveServerErrors[child.irNodeId]
                                ?: effectiveServerErrors[fi.field]
                            HolmFormFieldInputRow(
                                spec = fi,
                                value = currentDraft[fi.field],
                                error = fieldErr,
                                provenance = currentSources[fi.field],
                                showShimmer = fi.field in shimmerFields,
                                estimationNote = estimationNotes[fi.field],
                                quickAdjustments = quickAdjustments.filter { it.field == fi.field },
                                islandId = callbacks.islandId,
                                onValueChange = { updated ->
                                    val liveErr = if (fi.fieldType == FfiFieldType.NUMBER && updated is FfiHolmValue.Text) {
                                        fieldSpecs.firstOrNull { it.field == fi.field }?.let { fs ->
                                            HolmFormHelpers.validateNumericTextLive(fs, updated.value, isChinese)
                                        }
                                    } else {
                                        null
                                    }
                                    draftStore.setValue(
                                        key = formKey,
                                        field = fi.field,
                                        value = updated,
                                        provenance = FormFieldProvenance.MANUAL,
                                        liveError = liveErr,
                                    )
                                },
                            )
                        } else {
                            renderFallbackNode(child)
                        }
                    }

                    FormLevelErrorBanner(
                        formNodeId = node.irNodeId,
                        messages = unmatchedErrors,
                    )

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.End),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        OutlinedButton(
                            onClick = {
                                // Zero DB writes on Discard!
                                draftStore.clearDraft(formKey)
                                draftStore.hydrateIfNeeded(formKey, kind, fieldSpecs, System.currentTimeMillis())
                            },
                            modifier = Modifier.testTag("natural_draft_discard_${node.irNodeId}"),
                        ) {
                            Text(if (isChinese) "放弃" else "Discard")
                        }
                        Button(
                            onClick = {
                                when (
                                    val res = HolmFormHelpers.validateFormDraft(
                                        draft = draftStore.draft(formKey),
                                        form = kind,
                                        fields = fieldSpecs,
                                        nowMs = System.currentTimeMillis(),
                                        isChinese = isChinese,
                                    )
                                ) {
                                    is FormValidationResult.Invalid -> {
                                        draftStore.setLocalErrors(formKey, res.errors)
                                    }
                                    is FormValidationResult.Valid -> {
                                        draftStore.clearLocalErrors(formKey)
                                        dispatchFormSubmission(
                                            callbacks = callbacks,
                                            draftStore = draftStore,
                                            formKey = formKey,
                                            form = kind,
                                            fields = fieldSpecs,
                                            payload = res.payload,
                                            pendingAttachment = null,
                                            serverErrorsEmpty = effectiveServerErrors.isEmpty(),
                                            onCompleted = { ok ->
                                                if (ok) {
                                                    draftStore.setNaturalPreviewOpen(formKey, false)
                                                    draftStore.setNaturalInputText(formKey, "")
                                                }
                                            },
                                        )
                                    }
                                }
                            },
                            modifier = Modifier.testTag("natural_draft_confirm_${node.irNodeId}"),
                        ) {
                            Text(kind.submitLabel ?: if (isChinese) "确认入库" else "Confirm & Save")
                        }
                    }
                }
            }
        }
    }
}

// ============================================================================
// 7. A10.8 / A10.5 / A10.6: FormFieldInputRow (Flat, 1.2s Green Flash, Auto Enum,
//    Multiline, Material3 DatePickerDialog + TimePicker)
// ============================================================================

@Composable
private fun SoftGreenHighlightBox(
    active: Boolean,
    fieldName: String,
    reduceMotion: Boolean,
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    val theme = LocalHolmTheme.current
    val isDark = theme.bgCard.luminance() < 0.45f
    val animDuration = HolmReducedMotion.durationMillis(AI_GREEN_FLASH_DURATION_MS, reduceMotion)
    val bg by animateColorAsState(
        targetValue = if (active) {
            Color(0xFF22C55E).copy(alpha = if (isDark) 0.16f else 0.11f)
        } else {
            Color.Transparent
        },
        animationSpec = tween(animDuration),
        label = "ai_green_flash_bg",
    )
    val borderColor by animateColorAsState(
        targetValue = if (active) Color(0xFF22C55E).copy(alpha = 0.58f) else Color.Transparent,
        animationSpec = tween(animDuration),
        label = "ai_green_flash_border",
    )
    val shape = RoundedCornerShape(10.dp)
    Box(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(bg)
            .border(1.5.dp, borderColor, shape)
            .then(
                if (active) Modifier.testTag("field_shimmer_active_$fieldName") else Modifier,
            ),
    ) {
        content()
    }
}

@OptIn(ExperimentalLayoutApi::class, ExperimentalMaterial3Api::class)
@Composable
internal fun HolmFormFieldInputRow(
    spec: FfiFlatNodeKind.FieldInput,
    value: FfiHolmValue?,
    error: String?,
    onValueChange: (FfiHolmValue) -> Unit,
    provenance: FormFieldProvenance? = null,
    showShimmer: Boolean = false,
    estimationNote: String? = null,
    quickAdjustments: List<SmartFormQuickAdjustment> = emptyList(),
    islandId: String? = null,
    showRequiredAsterisk: Boolean = true,
) {
    val theme = LocalHolmTheme.current
    val reduceMotion = rememberHolmReducedMotion()
    val isChinese = remember { Locale.getDefault().language.startsWith("zh") }
    var showEstimateDetails by remember(spec.field) { mutableStateOf(false) }

    val labelText = resolveFieldInputLabelText(spec, showRequiredAsterisk)
    val isEstimated = provenance == FormFieldProvenance.ESTIMATED

    SoftGreenHighlightBox(
        active = showShimmer,
        fieldName = spec.field,
        reduceMotion = reduceMotion,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = if (showShimmer) 4.dp else 0.dp, vertical = if (showShimmer) 4.dp else 0.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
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
                            Text(labelText, style = MaterialTheme.typography.bodyLarge, color = theme.textPrimary)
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
                    val current = HolmFormHelpers.valueAsText(value).ifBlank { options.firstOrNull().orEmpty() }
                    val effectiveStyle = HolmFormHelpers.resolveEffectiveEnumStyle(spec.inputStyle, options.size)

                    fun displayOptionLabel(opt: String): String =
                        SeedLocalizationOverlay.enumOptionDisplayLabel(
                            canonicalValue = opt,
                            islandId = islandId,
                            isEnglish = !isChinese,
                            enumLabels = spec.enumLabels,
                        )

                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        when (effectiveStyle) {
                            FfiFieldInputStyle.SEGMENTED -> {
                                Text(
                                    text = labelText,
                                    style = MaterialTheme.typography.labelMedium,
                                    color = theme.textSecondary,
                                )
                                SingleChoiceSegmentedButtonRow(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .testTag("enum_segmented_${spec.field}"),
                                ) {
                                    options.forEachIndexed { idx, opt ->
                                        SegmentedButton(
                                            shape = SegmentedButtonDefaults.itemShape(index = idx, count = options.size),
                                            selected = current == opt,
                                            onClick = { onValueChange(FfiHolmValue.Text(opt)) },
                                            label = {
                                                Text(
                                                    text = displayOptionLabel(opt),
                                                    maxLines = 1,
                                                    overflow = TextOverflow.Ellipsis,
                                                )
                                            },
                                        )
                                    }
                                }
                            }

                            FfiFieldInputStyle.PILLS -> {
                                Text(
                                    text = labelText,
                                    style = MaterialTheme.typography.labelMedium,
                                    color = theme.textSecondary,
                                )
                                FlowRow(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .testTag("enum_pills_${spec.field}"),
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                    verticalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    options.forEach { opt ->
                                        val selected = current == opt
                                        Surface(
                                            shape = RoundedCornerShape(999.dp),
                                            color = if (selected) theme.accent.copy(alpha = 0.16f) else theme.bgSurface,
                                            border = BorderStroke(
                                                width = 1.dp,
                                                color = if (selected) theme.accent else theme.border,
                                            ),
                                            modifier = Modifier
                                                .clip(RoundedCornerShape(999.dp))
                                                .clickable { onValueChange(FfiHolmValue.Text(opt)) }
                                                .testTag("enum_pill_${spec.field}_$opt"),
                                        ) {
                                            Text(
                                                text = displayOptionLabel(opt),
                                                style = MaterialTheme.typography.labelMedium.copy(
                                                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                                                ),
                                                color = if (selected) theme.accent else theme.textPrimary,
                                                modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
                                            )
                                        }
                                    }
                                }
                            }

                            else -> {
                                var expanded by remember { mutableStateOf(false) }
                                Box(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .testTag("enum_dropdown_${spec.field}"),
                                ) {
                                    OutlinedTextField(
                                        value = displayOptionLabel(current),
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
                                                text = { Text(displayOptionLabel(opt)) },
                                                onClick = {
                                                    expanded = false
                                                    onValueChange(FfiHolmValue.Text(opt))
                                                },
                                            )
                                        }
                                    }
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

                    var showDateDialog by remember(spec.field) { mutableStateOf(false) }
                    var showTimeDialog by remember(spec.field) { mutableStateOf(false) }
                    var stagedUtcDateMillis by remember(spec.field) {
                        mutableStateOf(HolmFormHelpers.localTimestampToUtcMidnightMillis(ts))
                    }

                    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        OutlinedTextField(
                            value = display,
                            onValueChange = {},
                            readOnly = true,
                            label = { Text(labelText) },
                            isError = !error.isNullOrBlank(),
                            trailingIcon = {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(2.dp),
                                ) {
                                    TextButton(
                                        onClick = {
                                            onValueChange(FfiHolmValue.TimestampMs(System.currentTimeMillis()))
                                        },
                                        contentPadding = PaddingValues(horizontal = 6.dp, vertical = 2.dp),
                                        modifier = Modifier.testTag("timestamp_now_${spec.field}"),
                                    ) {
                                        Text(if (isChinese) "现在" else "Now")
                                    }
                                    IconButton(
                                        onClick = {
                                            stagedUtcDateMillis = HolmFormHelpers.localTimestampToUtcMidnightMillis(ts)
                                            showDateDialog = true
                                        },
                                        modifier = Modifier.testTag("timestamp_pick_${spec.field}"),
                                    ) {
                                        Icon(
                                            imageVector = Icons.Rounded.Schedule,
                                            contentDescription = stringResource(R.string.form_date_pick),
                                            tint = theme.accent,
                                        )
                                    }
                                }
                            },
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable {
                                    stagedUtcDateMillis = HolmFormHelpers.localTimestampToUtcMidnightMillis(ts)
                                    showDateDialog = true
                                },
                        )
                        if (!error.isNullOrBlank()) {
                            Text(error, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.labelSmall)
                        }
                    }

                    if (showDateDialog) {
                        val datePickerState = rememberDatePickerState(
                            initialSelectedDateMillis = stagedUtcDateMillis,
                        )
                        DatePickerDialog(
                            onDismissRequest = { showDateDialog = false },
                            confirmButton = {
                                TextButton(
                                    onClick = {
                                        stagedUtcDateMillis = datePickerState.selectedDateMillis ?: stagedUtcDateMillis
                                        showDateDialog = false
                                        showTimeDialog = true
                                    },
                                ) {
                                    Text(if (isChinese) "下一步" else "Next")
                                }
                            },
                            dismissButton = {
                                TextButton(onClick = { showDateDialog = false }) {
                                    Text(stringResource(R.string.action_cancel))
                                }
                            },
                        ) {
                            DatePicker(state = datePickerState)
                        }
                    }

                    if (showTimeDialog) {
                        val localCal = remember(ts) {
                            Calendar.getInstance().apply { timeInMillis = ts }
                        }
                        val timePickerState = rememberTimePickerState(
                            initialHour = localCal.get(Calendar.HOUR_OF_DAY),
                            initialMinute = localCal.get(Calendar.MINUTE),
                            is24Hour = true,
                        )
                        AlertDialog(
                            onDismissRequest = { showTimeDialog = false },
                            title = { Text(stringResource(R.string.form_date_pick)) },
                            text = {
                                Box(
                                    modifier = Modifier.fillMaxWidth(),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    TimePicker(state = timePickerState)
                                }
                            },
                            dismissButton = {
                                TextButton(onClick = { showTimeDialog = false }) {
                                    Text(stringResource(R.string.action_cancel))
                                }
                            },
                            confirmButton = {
                                Button(
                                    onClick = {
                                        val combined = HolmFormHelpers.combineUtcDateAndLocalTimeMillis(
                                            utcDateMillis = stagedUtcDateMillis,
                                            hourOfDay = timePickerState.hour,
                                            minute = timePickerState.minute,
                                        )
                                        showTimeDialog = false
                                        onValueChange(FfiHolmValue.TimestampMs(combined))
                                    },
                                ) {
                                    Text(stringResource(R.string.action_confirm))
                                }
                            },
                        )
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
                        modifier = Modifier
                            .fillMaxWidth()
                            .testTag("field_input_${spec.field}"),
                    )
                }

                else -> {
                    val text = HolmFormHelpers.valueAsText(value)
                    val multiline = HolmFormHelpers.isMultilineTextInput(spec.inputStyle, spec.role)
                    OutlinedTextField(
                        value = text,
                        onValueChange = { onValueChange(FfiHolmValue.Text(it)) },
                        label = { Text(labelText) },
                        placeholder = spec.placeholder?.let { { Text(it) } },
                        singleLine = !multiline,
                        minLines = if (multiline) 3 else 1,
                        maxLines = if (multiline) 8 else 1,
                        isError = !error.isNullOrBlank(),
                        supportingText = error?.let { { Text(it) } },
                        modifier = Modifier
                            .fillMaxWidth()
                            .testTag("field_input_${spec.field}"),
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
}

// ============================================================================
// 8. A12: Sortable List Drag-and-Drop & Bounded `↑` / `↓` Reorder
// ============================================================================

@Composable
internal fun HolmSortableList(
    node: FfiFlatResolvedNode,
    kind: FfiFlatNodeKind.List,
    children: List<FfiFlatResolvedNode>,
    canReorder: Boolean,
    callbacks: ArenaCallbacks,
    renderRowChild: @Composable (FfiFlatResolvedNode) -> Unit,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    val isChinese = remember { Locale.getDefault().language.startsWith("zh") }
    val shape = RoundedCornerShape(theme.cornerRadius)

    // When reorder is NOT active, preserve the exact pixel-identical baseline list layout!
    if (!canReorder) {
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
                        renderRowChild(child)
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
        return
    }

    val sortEntity = kind.sortEntity.orEmpty()
    val sortField = kind.sortField.orEmpty()
    val origIndexById = remember(kind.rowRecordIds) {
        kind.rowRecordIds.withIndex().associate { (idx, id) -> id to idx }
    }
    val optimisticIdsState = remember(node.irNodeId) {
        mutableStateOf(kind.rowRecordIds)
    }
    var draggingRecordId by remember(node.irNodeId) { mutableStateOf<String?>(null) }
    var dragOffsetY by remember(node.irNodeId) { mutableFloatStateOf(0f) }
    var preDragOrder by remember(node.irNodeId) { mutableStateOf<List<String>?>(null) }
    val rowHeightsPx = remember(node.irNodeId) { mutableStateMapOf<String, Float>() }

    LaunchedEffect(kind.rowRecordIds) {
        if (draggingRecordId == null) {
            optimisticIdsState.value = kind.rowRecordIds
        }
    }

    val optimisticIds = optimisticIdsState.value
    val latestCallbacksState = rememberUpdatedState(callbacks)
    val latestSortEntityState = rememberUpdatedState(sortEntity)
    val latestSortFieldState = rememberUpdatedState(sortField)

    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, shape)
            .testTag("sortable_list_${node.irNodeId}"),
    ) {
        optimisticIds.forEachIndexed { displayIdx, recordId ->
            val origIdx = origIndexById[recordId] ?: return@forEachIndexed
            val child = children.getOrNull(origIdx) ?: return@forEachIndexed
            val onDelete = kind.onDeleteActions.getOrNull(origIdx)
            androidx.compose.runtime.key(recordId) {
                val isDragging = draggingRecordId == recordId

                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .zIndex(if (isDragging) 1f else 0f)
                        .graphicsLayer {
                            translationY = if (isDragging) dragOffsetY else 0f
                        }
                        .background(
                            if (isDragging) theme.accent.copy(alpha = 0.08f) else Color.Transparent,
                        )
                        .onSizeChanged { sz ->
                            if (sz.height > 0) {
                                rowHeightsPx[recordId] = sz.height.toFloat()
                            }
                        }
                        .testTag("sortable_row_${node.irNodeId}_$recordId"),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(
                        modifier = Modifier
                            .sizeIn(minWidth = 36.dp, minHeight = 48.dp)
                            .pointerInput(node.irNodeId, recordId) {
                                detectDragGestures(
                                    onDragStart = {
                                        preDragOrder = optimisticIdsState.value
                                        draggingRecordId = recordId
                                        dragOffsetY = 0f
                                    },
                                    onDrag = { change, dragAmount ->
                                        change.consume()
                                        dragOffsetY += dragAmount.y
                                        var curIds = optimisticIdsState.value
                                        var curIdx = curIds.indexOf(recordId)
                                        while (curIdx >= 0) {
                                            if (curIdx < curIds.lastIndex) {
                                                val nextId = curIds[curIdx + 1]
                                                val stepPx = (rowHeightsPx[nextId] ?: 110f).coerceAtLeast(48f)
                                                if (dragOffsetY > stepPx * 0.55f) {
                                                    curIds = HolmListReorderHelper.moveItem(curIds, curIdx, curIdx + 1)
                                                    optimisticIdsState.value = curIds
                                                    dragOffsetY -= stepPx
                                                    curIdx += 1
                                                    continue
                                                }
                                            }
                                            if (curIdx > 0) {
                                                val prevId = curIds[curIdx - 1]
                                                val stepPx = (rowHeightsPx[prevId] ?: 110f).coerceAtLeast(48f)
                                                if (dragOffsetY < -stepPx * 0.55f) {
                                                    curIds = HolmListReorderHelper.moveItem(curIds, curIdx, curIdx - 1)
                                                    optimisticIdsState.value = curIds
                                                    dragOffsetY += stepPx
                                                    curIdx -= 1
                                                    continue
                                                }
                                            }
                                            break
                                        }
                                    },
                                    onDragEnd = {
                                        val before = preDragOrder
                                        val finalIds = optimisticIdsState.value
                                        draggingRecordId = null
                                        dragOffsetY = 0f
                                        preDragOrder = null
                                        if (before != null && finalIds != before) {
                                            latestCallbacksState.value.onReorderRecords(
                                                latestSortEntityState.value,
                                                latestSortFieldState.value,
                                                finalIds,
                                            ) {
                                                optimisticIdsState.value = before
                                            }
                                        }
                                    },
                                    onDragCancel = {
                                        preDragOrder?.let { optimisticIdsState.value = it }
                                        draggingRecordId = null
                                        dragOffsetY = 0f
                                        preDragOrder = null
                                    },
                                )
                            }
                            .padding(start = 6.dp)
                            .testTag("list_drag_handle_${node.irNodeId}_$recordId"),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.DragIndicator,
                            contentDescription = if (isChinese) "拖拽调整顺序" else "Drag to reorder",
                            tint = if (isDragging) theme.accent else theme.textSecondary,
                            modifier = Modifier.size(20.dp),
                        )
                    }

                    Box(modifier = Modifier.weight(1f)) {
                        renderRowChild(child)
                    }

                    IconButton(
                        onClick = {
                            val before = optimisticIdsState.value
                            if (displayIdx > 0) {
                                val next = HolmListReorderHelper.moveItem(before, displayIdx, displayIdx - 1)
                                optimisticIdsState.value = next
                                callbacks.onReorderRecords(sortEntity, sortField, next) {
                                    optimisticIdsState.value = before
                                }
                            }
                        },
                        enabled = displayIdx > 0,
                        modifier = Modifier
                            .size(36.dp)
                            .testTag("list_move_up_${node.irNodeId}_$recordId"),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.KeyboardArrowUp,
                            contentDescription = if (isChinese) "上移" else "Move up",
                            tint = if (displayIdx > 0) theme.textSecondary else theme.border,
                            modifier = Modifier.size(20.dp),
                        )
                    }

                    IconButton(
                        onClick = {
                            val before = optimisticIdsState.value
                            if (displayIdx < before.lastIndex) {
                                val next = HolmListReorderHelper.moveItem(before, displayIdx, displayIdx + 1)
                                optimisticIdsState.value = next
                                callbacks.onReorderRecords(sortEntity, sortField, next) {
                                    optimisticIdsState.value = before
                                }
                            }
                        },
                        enabled = displayIdx < optimisticIds.lastIndex,
                        modifier = Modifier
                            .size(36.dp)
                            .testTag("list_move_down_${node.irNodeId}_$recordId"),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.KeyboardArrowDown,
                            contentDescription = if (isChinese) "下移" else "Move down",
                            tint = if (displayIdx < optimisticIds.lastIndex) theme.textSecondary else theme.border,
                            modifier = Modifier.size(20.dp),
                        )
                    }

                    if (onDelete != null) {
                        IconButton(
                            onClick = { callbacks.onAction(onDelete, emptyMap()) },
                            modifier = Modifier.size(36.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Outlined.Delete,
                                contentDescription = stringResource(R.string.action_delete),
                                tint = theme.danger,
                                modifier = Modifier.size(19.dp),
                            )
                        }
                    }
                }

                if (displayIdx < optimisticIds.lastIndex) {
                    HorizontalDivider(color = theme.border)
                }
            }
        }
    }
}
