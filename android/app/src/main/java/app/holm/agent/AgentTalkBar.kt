package app.holm.agent

import android.Manifest
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material.icons.rounded.AttachFile
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.ChatBubbleOutline
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material.icons.rounded.Stop
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusManager
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalViewConfiguration
import androidx.compose.ui.platform.SoftwareKeyboardController
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.holm.modelhub.ReasoningEffortPill
import app.holm.network.ModelReasoningCapability
import app.holm.theme.LocalHolmTheme
import app.holm.ui.HolmReducedMotion
import app.holm.ui.rememberHolmReducedMotion
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.Locale
import kotlin.math.abs
import kotlin.math.hypot

/**
 * Pure policy for A9 mobile keyboard dismissal with 100% zero conflict against A7 interactive primitives
 * (`StampGrid` 450ms hold, `CompareSlider` / `NativeSketch` / `PebbleJar` / `TactileDial` / `Moodboard` drags).
 */
object KeyboardDismissPolicy {
    const val MAX_TAP_DURATION_MS: Long = 250L

    fun shouldDismissOnTap(
        dxPx: Float,
        dyPx: Float,
        durationMs: Long,
        touchSlopPx: Float,
        insideFocusedInput: Boolean = false,
    ): Boolean {
        if (insideFocusedInput) return false
        if (durationMs >= MAX_TAP_DURATION_MS) return false
        return hypot(dxPx.toDouble(), dyPx.toDouble()) < touchSlopPx.toDouble()
    }

    fun shouldDismissOnPreScroll(deltaY: Float, touchSlopPx: Float): Boolean =
        abs(deltaY) > touchSlopPx
}

/**
 * A9: Strictly non-consuming outside-tap keyboard dismissal modifier (Design v2 §2.9.2).
 * Observes `PointerEventPass.Initial` without EVER calling `change.consume()`, so buttons,
 * links, and A7 tactile gestures (450ms hold / drags) pass through untouched.
 */
fun Modifier.dismissKeyboardOnOutsideTap(
    focusManager: FocusManager,
    keyboardController: SoftwareKeyboardController?,
    onOutsideTap: (() -> Unit)? = null,
    isPointInsideFocusedInput: ((Offset) -> Boolean)? = null,
): Modifier = pointerInput(focusManager, keyboardController, onOutsideTap, isPointInsideFocusedInput) {
    val touchSlop = viewConfiguration.touchSlop
    awaitEachGesture {
        // Observe at the Initial pass (never consuming) so A7 gestures and child controls
        // receive the full event stream untouched.
        val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
        val downPos = down.position
        val downTimeMs = down.uptimeMillis
        var maxDx = 0f
        var maxDy = 0f
        while (true) {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            val change = event.changes.firstOrNull { it.id == down.id } ?: break
            val dx = change.position.x - downPos.x
            val dy = change.position.y - downPos.y
            if (hypot(dx.toDouble(), dy.toDouble()) > hypot(maxDx.toDouble(), maxDy.toDouble())) {
                maxDx = dx
                maxDy = dy
            }
            if (!change.pressed) {
                val elapsed = change.uptimeMillis - downTimeMs
                // Observe this same up event at the Final pass to learn whether a focused text
                // input or child control already claimed the touch (without consuming anything).
                val finalEvent = awaitPointerEvent(PointerEventPass.Final)
                val consumedByChild = change.isConsumed || finalEvent.changes.any { it.isConsumed }
                val insideFocusedInput = isPointInsideFocusedInput?.invoke(downPos) ?: false
                if (!consumedByChild && KeyboardDismissPolicy.shouldDismissOnTap(
                        dxPx = maxDx,
                        dyPx = maxDy,
                        durationMs = elapsed,
                        touchSlopPx = touchSlop,
                        insideFocusedInput = insideFocusedInput,
                    )
                ) {
                    focusManager.clearFocus(force = false)
                    keyboardController?.hide()
                    onOutsideTap?.invoke()
                }
                break
            }
        }
    }
}

/**
 * A9: Non-consuming scroll keyboard dismissal connection (Design v2 §2.9.2).
 * Always returns `Offset.Zero` so scroll distance is never stolen.
 */
@Composable
fun rememberDismissKeyboardOnScrollConnection(
    focusManager: FocusManager = LocalFocusManager.current,
    keyboardController: SoftwareKeyboardController? = LocalSoftwareKeyboardController.current,
): NestedScrollConnection {
    val touchSlopPx = LocalViewConfiguration.current.touchSlop
    return remember(focusManager, keyboardController, touchSlopPx) {
        object : NestedScrollConnection {
            override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
                if (KeyboardDismissPolicy.shouldDismissOnPreScroll(available.y, touchSlopPx)) {
                    focusManager.clearFocus(force = false)
                    keyboardController?.hide()
                }
                return Offset.Zero
            }
        }
    }
}

/**
 * Bottom floating pill conversation bar for mobile thumb ergonomics (Design v3 §1.3 & §5.2):
 * - Single free-text input (no `[记|问|塑]` mode switch) with dynamic island-aware placeholders
 * - Automatic keyboard avoidance via `imePadding()`
 * - On-device voice recognition (`EXTRA_PREFER_OFFLINE = true`) with quiet keyboard fallback
 * - Image attachment resized to `<= 1280px` JPEG with EXIF stripped
 * - Pure write success clears input immediately and emits a 4s bottom toast
 * - Q&A answer card collapses cleanly to a tiny "上次问答" pill
 * - Strictly zero engineering jargon in user-facing UI
 */
@Composable
fun AgentTalkBar(
    session: HolmAgentSession,
    islandId: String?,
    activeIslandName: String?,
    isModelConfigured: Boolean,
    onOpenModelSettings: () -> Unit,
    onNavigateToIsland: (String) -> Unit,
    onRequestExportFileTarget: (AgentPendingConfirmation) -> Unit,
    modifier: Modifier = Modifier,
    isChinese: Boolean = Locale.getDefault().language.startsWith("zh"),
    onNavigateToRecord: ((islandId: String, recordId: String?) -> Unit)? = null,
    onPinIslandToTodaySpace: ((islandId: String) -> Unit)? = null,
    reasoningCapability: ModelReasoningCapability? = null,
    currentReasoningEffort: String? = null,
    onSelectReasoningEffort: ((String?) -> Unit)? = null,
    onManageHabits: (() -> Unit)? = null,
) {
    val state by session.state.collectAsState()
    val draftResetTick by session.draftResetTick.collectAsState()
    val theme = LocalHolmTheme.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val keyboard = LocalSoftwareKeyboardController.current
    val reduceMotion = rememberHolmReducedMotion()
    val animMs = HolmReducedMotion.durationMillis(180, reduceMotion)

    // Item115 (C-LEAK-01 / B-ABANDON-RESIDUE-01): the draft is scoped to the
    // island context. Keying on islandId clears it on island switch, and
    // draftResetTick clears it for "新对话"/abandon within the same island.
    var inputText by remember(islandId, draftResetTick) { mutableStateOf("") }
    var emptyInputHint by remember { mutableStateOf<String?>(null) }
    var placeholderTick by remember(activeIslandName) { mutableIntStateOf(0) }
    var isProcessingImage by remember { mutableStateOf(false) }
    // Item115 P1 (C-LEAK-01 follow-up): an in-flight image preparation is
    // tied to the draft generation captured at pick time. Switching island /
    // starting a new chat / abandoning bumps draftResetTick; the job is
    // cancelled and its late result is dropped unless that generation still
    // matches the active one.
    var imagePrepareJob by remember { mutableStateOf<Job?>(null) }
    var voiceStartGeneration by remember { mutableIntStateOf(0) }

    // Item 80: local editable view of this turn's injected habits.
    var memoryPanelOpen by remember { mutableStateOf(false) }
    var memoryEntries by remember(state.lastInjectedMemories) {
        mutableStateOf(AgentMemoryPanel.fromInjected(state.lastInjectedMemories))
    }

    // Rotate natural placeholder examples every 6s when idle & empty.
    LaunchedEffect(activeIslandName, inputText.isEmpty()) {
        if (inputText.isNotEmpty()) return@LaunchedEffect
        while (true) {
            delay(6_000L)
            placeholderTick += 1
        }
    }

    // Auto-dismiss pure-write toast after durationMs (4s for add_record, 5s otherwise).
    LaunchedEffect(state.toast?.id) {
        val toast = state.toast ?: return@LaunchedEffect
        delay(toast.durationMs)
        if (state.toast?.id == toast.id) {
            session.dismissToast()
        }
    }

    // On-device speech recognizer (quietly falls back to keyboard when denied/unavailable).
    val voiceInput = remember(context) { OnDeviceVoiceInput(context) }
    val voiceState by voiceInput.state.collectAsState()
    DisposableEffect(voiceInput) {
        onDispose { voiceInput.dispose() }
    }
    // Invalidate every in-flight composer media/transcription result when the
    // draft context changes (island switch, new chat, abandon).
    DisposableEffect(islandId, draftResetTick) {
        onDispose {
            imagePrepareJob?.cancel()
            imagePrepareJob = null
            isProcessingImage = false
            voiceInput.stopListening()
        }
    }

    LaunchedEffect(voiceState) {
        when (val vs = voiceState) {
            is VoiceInputState.Result -> {
                // A transcript started under a previous island/generation must
                // never land in the new draft (same cross-island leak class as
                // the late image result).
                if (voiceStartGeneration != session.draftResetTick.value) {
                    voiceInput.reset()
                    return@LaunchedEffect
                }
                inputText = if (inputText.isBlank()) vs.text else "$inputText ${vs.text}"
                voiceInput.reset()
            }
            VoiceInputState.QuietFallbackToKeyboard -> {
                voiceInput.reset()
            }
            else -> Unit
        }
    }

    val recordAudioLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.RequestPermission(),
    ) { granted ->
        if (granted) {
            voiceStartGeneration = session.draftResetTick.value
            voiceInput.startListening()
        } else {
            voiceInput.onPermissionDenied()
        }
    }

    val photoPickerLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.PickVisualMedia(),
    ) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        val generationAtPick = session.draftResetTick.value
        // Supersede any earlier preparation: its result must not attach after
        // this pick (and it is generation-guarded anyway).
        imagePrepareJob?.cancel()
        isProcessingImage = true
        val job = scope.launch {
            try {
                val prepared = withContext(Dispatchers.IO) {
                    AgentImageResizer.readAndPrepare(context, uri)
                }
                prepared.onSuccess { img ->
                    session.attachPendingImageIfCurrent(img, generationAtPick)
                }
            } finally {
                // Only this job owns the spinner/reference; a superseded job
                // must not clear a newer job's processing state.
                if (imagePrepareJob === coroutineContext[Job]) {
                    imagePrepareJob = null
                    isProcessingImage = false
                }
            }
        }
        imagePrepareJob = job
    }

    fun submitCurrent() {
        val trimmed = inputText.trim()
        if (trimmed.isEmpty() && state.pendingImage == null) {
            emptyInputHint = if (isChinese) "先写一句话或附一张图再发送" else "Type a note or attach a photo first"
            return
        }
        emptyInputHint = null
        if (!isModelConfigured) {
            session.sendMessage(trimmed)
            return
        }
        session.sendMessage(trimmed)
        inputText = ""
        keyboard?.hide()
    }

    val isListening = voiceState is VoiceInputState.Listening
    val listeningPartial = (voiceState as? VoiceInputState.Listening)?.partialText.orEmpty()

    Column(
        modifier = modifier
            .fillMaxWidth()
            .imePadding()
            .padding(horizontal = 14.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        // --- Collapsible Q&A answer card ---
        val qa = state.qaCard
        AnimatedVisibility(
            visible = qa != null,
            enter = fadeIn(tween(animMs)) + slideInVertically(tween(animMs)) { it / 4 },
            exit = fadeOut(tween(animMs)),
        ) {
            if (qa != null) {
                if (qa.isCollapsed) {
                    Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                        Surface(
                            shape = RoundedCornerShape(999.dp),
                            color = theme.bgCard,
                            border = BorderStroke(1.dp, theme.border),
                            shadowElevation = 4.dp,
                            modifier = Modifier.clickable { session.expandQaCard() },
                        ) {
                            Row(
                                modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(5.dp),
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.ChatBubbleOutline,
                                    contentDescription = null,
                                    tint = theme.accent,
                                    modifier = Modifier.size(14.dp),
                                )
                                Text(
                                    text = if (isChinese) "上次问答" else "Last answer",
                                    style = MaterialTheme.typography.labelMedium,
                                    color = theme.textPrimary,
                                )
                            }
                        }
                    }
                } else {
                    Surface(
                        shape = RoundedCornerShape(16.dp),
                        color = theme.bgCard,
                        border = BorderStroke(1.dp, theme.border),
                        shadowElevation = 6.dp,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column(
                            modifier = Modifier.padding(14.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Text(
                                    text = qa.question.take(40),
                                    style = MaterialTheme.typography.labelMedium,
                                    color = theme.textSecondary,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.weight(1f),
                                )
                                IconButton(
                                    onClick = { session.collapseQaCard() },
                                    modifier = Modifier.size(24.dp),
                                ) {
                                    Icon(
                                        imageVector = Icons.Rounded.Close,
                                        contentDescription = if (isChinese) "收起" else "Collapse",
                                        tint = theme.textSecondary,
                                        modifier = Modifier.size(16.dp),
                                    )
                                }
                            }
                            Text(
                                text = qa.answerText,
                                style = MaterialTheme.typography.bodyMedium,
                                color = theme.textPrimary,
                            )
                            qa.writeActionCard?.let { writeCard ->
                                InlineWriteActionRow(
                                    card = writeCard,
                                    isChinese = isChinese,
                                    onView = {
                                        val targetRecord = if (writeCard.toolName == "delete_record") null else writeCard.recordId.takeIf { it.isNotBlank() }
                                        if (onNavigateToRecord != null) {
                                            onNavigateToRecord(writeCard.islandId, targetRecord)
                                        } else {
                                            onNavigateToIsland(writeCard.islandId)
                                        }
                                    },
                                    onUndo = { session.undoWriteActionCard(writeCard) },
                                )
                            }
                            qa.miniWidget?.let { widget ->
                                MiniWidgetBubble(
                                    widget = widget,
                                    onPinClick = { session.pinMiniWidget(it) },
                                    isChinese = isChinese,
                                )
                            }
                            val pinTarget = qa.targetIslandIdForTodayPin
                            if (!pinTarget.isNullOrBlank() && onPinIslandToTodaySpace != null) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.End,
                                ) {
                                    TextButton(onClick = { onPinIslandToTodaySpace(pinTarget) }) {
                                        Text(
                                            text = if (isChinese) "置顶到今日空间" else "Pin to Today",
                                            style = MaterialTheme.typography.labelMedium,
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // --- Item 80: transparent "used N of your habits" capsule + panel ---
        InjectedMemoryCapsule(
            count = state.lastInjectedMemories.size,
            isChinese = isChinese,
            onClick = { memoryPanelOpen = true },
        )

        // --- Lightweight Opt-In Memory Suggestion Chip ("记住这个习惯？") ---
        val memSuggestion = state.pendingMemorySuggestion
        if (memSuggestion != null) {
            Surface(
                shape = RoundedCornerShape(14.dp),
                color = theme.accent.copy(alpha = 0.08f),
                border = BorderStroke(1.dp, theme.accent.copy(alpha = 0.30f)),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        text = if (isChinese) {
                            "记住这个习惯？「${memSuggestion.content}」"
                        } else {
                            "Remember this habit? \"${memSuggestion.content}\""
                        },
                        style = MaterialTheme.typography.labelMedium,
                        color = theme.textPrimary,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    TextButton(onClick = { session.dismissMemorySuggestion() }) {
                        Text(if (isChinese) "忽略" else "Ignore")
                    }
                    Button(
                        onClick = { session.acceptMemorySuggestion() },
                        contentPadding = ButtonDefaults.TextButtonContentPadding,
                    ) {
                        Text(if (isChinese) "记住" else "Remember")
                    }
                }
            }
        }

        // --- Batch / Export / Sync confirmation card ---
        val confirm = state.pendingConfirmation
        if (confirm != null) {
            Surface(
                shape = RoundedCornerShape(16.dp),
                color = theme.bgCard,
                border = BorderStroke(1.dp, theme.accent.copy(alpha = 0.45f)),
                shadowElevation = 6.dp,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(
                    modifier = Modifier.padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        text = confirm.summary,
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        color = theme.textPrimary,
                    )
                    confirm.detailLines.forEach { line ->
                        Text(
                            text = "• $line",
                            style = MaterialTheme.typography.bodySmall,
                            color = theme.textSecondary,
                        )
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                    ) {
                        OutlinedButton(onClick = { session.dismissConfirmation() }) {
                            Text(if (isChinese) "取消" else "Cancel")
                        }
                        Button(
                            onClick = {
                                if (confirm.toolName == "export_html" || confirm.toolName == "sync_markdown") {
                                    onRequestExportFileTarget(confirm)
                                } else {
                                    session.confirmPendingAction()
                                }
                            },
                        ) {
                            Text(if (isChinese) "确认执行" else "Apply")
                        }
                    }
                }
            }
        }

        // --- Schema choice card (unknown fields on add_record) ---
        val schemaChoice = state.pendingSchemaChoice
        if (schemaChoice != null) {
            Surface(
                shape = RoundedCornerShape(16.dp),
                color = theme.bgCard,
                border = BorderStroke(1.dp, theme.border),
                shadowElevation = 6.dp,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(
                    modifier = Modifier.padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        text = schemaChoice.noteSummary,
                        style = MaterialTheme.typography.bodySmall,
                        color = theme.textPrimary,
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                    ) {
                        OutlinedButton(onClick = { session.resolveSchemaChoice(addField = false) }) {
                            Text(if (isChinese) "放进备注" else "Save as note")
                        }
                        Button(onClick = { session.resolveSchemaChoice(addField = true) }) {
                            Text(if (isChinese) "顺手新增这个字段" else "Add this field")
                        }
                    }
                }
            }
        }

        // --- Gentle notice / 1-step connect model card (ZERO red error boxes) ---
        val notice = state.notice
        if (notice != null) {
            Surface(
                shape = RoundedCornerShape(14.dp),
                color = theme.accent.copy(alpha = 0.08f),
                border = BorderStroke(1.dp, theme.accent.copy(alpha = 0.30f)),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.AutoAwesome,
                        contentDescription = null,
                        tint = theme.accent,
                        modifier = Modifier.size(16.dp),
                    )
                    Text(
                        text = notice.message,
                        style = MaterialTheme.typography.bodySmall,
                        color = theme.textPrimary,
                        modifier = Modifier.weight(1f),
                    )
                    if (notice.showConnectModelAction) {
                        TextButton(
                            onClick = {
                                session.dismissNotice()
                                onOpenModelSettings()
                            },
                        ) {
                            Text(AgentHumanCopy.connectModelButton(isChinese))
                        }
                    } else {
                        IconButton(
                            onClick = { session.dismissNotice() },
                            modifier = Modifier.size(22.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.Close,
                                contentDescription = if (isChinese) "关闭" else "Dismiss",
                                tint = theme.textSecondary,
                                modifier = Modifier.size(14.dp),
                            )
                        }
                    }
                }
            }
        }

        // --- Paused for safety turn cap ---
        if (state.pausedForMaxTurns) {
            Surface(
                shape = RoundedCornerShape(14.dp),
                color = theme.bgCard,
                border = BorderStroke(1.dp, theme.border),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        text = state.pausedReason ?: AgentHumanCopy.maxTurnsPausedMessage(isChinese),
                        style = MaterialTheme.typography.bodySmall,
                        color = theme.textSecondary,
                        modifier = Modifier.weight(1f),
                    )
                    Button(
                        onClick = { session.continueAfterMaxTurns() },
                        contentPadding = ButtonDefaults.ContentPadding,
                    ) {
                        Text(if (isChinese) "继续" else "Continue")
                    }
                }
            }
        }

        // --- 4s Light Toast for pure writes (`✓ 已记入「小岛名」 · 查看 · 撤销`) ---
        val toast = state.toast
        AnimatedVisibility(
            visible = toast != null,
            enter = fadeIn(tween(animMs)) + slideInVertically(tween(animMs)) { it / 2 },
            exit = fadeOut(tween(animMs)),
        ) {
            if (toast != null) {
                Surface(
                    shape = RoundedCornerShape(999.dp),
                    color = theme.textPrimary,
                    shadowElevation = 6.dp,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 14.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.CheckCircle,
                            contentDescription = null,
                            tint = theme.positive,
                            modifier = Modifier.size(16.dp),
                        )
                        Text(
                            text = toast.message,
                            style = MaterialTheme.typography.bodySmall,
                            color = theme.bgCard,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f),
                        )
                        if (toast.routedFromOtherIsland && !toast.targetIslandId.isNullOrBlank()) {
                            Text(
                                text = if (isChinese) "查看" else "View",
                                style = MaterialTheme.typography.labelMedium.copy(fontWeight = FontWeight.SemiBold),
                                color = theme.accent,
                                modifier = Modifier.clickable {
                                    onNavigateToIsland(toast.targetIslandId)
                                    session.dismissToast()
                                },
                            )
                        }
                        if (!toast.undoToken.isNullOrBlank()) {
                            Text(
                                text = if (isChinese) "撤销" else "Undo",
                                style = MaterialTheme.typography.labelMedium.copy(fontWeight = FontWeight.SemiBold),
                                color = theme.bgCard.copy(alpha = 0.92f),
                                modifier = Modifier.clickable {
                                    session.undoAction(toast.undoToken)
                                },
                            )
                        }
                    }
                }
            }
        }

        // --- Item 81: semantic tool process card (current step + expandable) ---
        AgentProcessCard(
            steps = state.toolSteps,
            isRunning = state.isRunning,
            isChinese = isChinese,
        )

        // --- Compact running / streaming pill ---
        if (state.isRunning || isListening) {
            Surface(
                shape = RoundedCornerShape(14.dp),
                color = theme.bgCard.copy(alpha = 0.96f),
                border = BorderStroke(1.dp, theme.border),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 7.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(14.dp),
                        strokeWidth = 2.dp,
                        color = theme.accent,
                    )
                    Text(
                        text = when {
                            isListening && listeningPartial.isNotBlank() -> listeningPartial
                            isListening -> if (isChinese) "正在聆听…" else "Listening…"
                            state.streamingText.isNotBlank() -> state.streamingText.takeLast(120)
                            else -> state.statusLabel ?: if (isChinese) "正在处理…" else "Working…"
                        },
                        style = MaterialTheme.typography.labelMedium,
                        color = theme.textSecondary,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                }
            }
        }

        // --- Focus chip ("🎯 已聚焦：...") + Compact Reasoning Pill (State 1/2 only) + Pending Image thumbnail ---
        val focused = state.focusedBlock
        val pendingImage = state.pendingImage
        val showReasoningPill = reasoningCapability != null && onSelectReasoningEffort != null &&
            reasoningCapability.support != app.holm.network.ReasoningCapabilitySupport.UNSUPPORTED_OR_OMITTED
        if (focused != null || pendingImage != null || isProcessingImage || showReasoningPill) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (focused != null) {
                    val focusPrefix = if (focused.entryMode == SessionEntryMode.RECORD_FOCUS) {
                        if (isChinese) "已聚焦记录：" else "Focused entry: "
                    } else {
                        if (isChinese) "已聚焦区块：" else "Focused block: "
                    }
                    Surface(
                        shape = RoundedCornerShape(999.dp),
                        color = theme.accent.copy(alpha = 0.12f),
                        border = BorderStroke(1.dp, theme.accent.copy(alpha = 0.35f)),
                    ) {
                        Row(
                            modifier = Modifier.padding(start = 10.dp, end = 4.dp, top = 3.dp, bottom = 3.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Text(
                                text = "$focusPrefix${focused.label.take(20)}",
                                style = MaterialTheme.typography.labelSmall,
                                color = theme.accent,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            IconButton(
                                onClick = { session.setCanvasFocus(null) },
                                modifier = Modifier.size(18.dp),
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.Close,
                                    contentDescription = if (isChinese) "取消选中" else "Clear focus",
                                    tint = theme.accent,
                                    modifier = Modifier.size(12.dp),
                                )
                            }
                        }
                    }
                }
                if (showReasoningPill && reasoningCapability != null && onSelectReasoningEffort != null) {
                    ReasoningEffortPill(
                        capability = reasoningCapability,
                        currentEffort = currentReasoningEffort,
                        onSelectEffort = onSelectReasoningEffort,
                        isChinese = isChinese,
                    )
                }
                if (pendingImage != null) {
                    val thumb = remember(pendingImage.thumbJpegBytes) {
                        runCatching {
                            BitmapFactory.decodeByteArray(
                                pendingImage.thumbJpegBytes,
                                0,
                                pendingImage.thumbJpegBytes.size,
                            )?.asImageBitmap()
                        }.getOrNull()
                    }
                    Box(
                        modifier = Modifier
                            .size(38.dp)
                            .clip(RoundedCornerShape(8.dp))
                            .border(1.dp, theme.border, RoundedCornerShape(8.dp)),
                    ) {
                        if (thumb != null) {
                            Image(
                                bitmap = thumb,
                                contentDescription = null,
                                contentScale = ContentScale.Crop,
                                modifier = Modifier.matchParentSize(),
                            )
                        }
                        Box(
                            modifier = Modifier
                                .align(Alignment.TopEnd)
                                .size(16.dp)
                                .clip(CircleShape)
                                .background(theme.textPrimary.copy(alpha = 0.78f))
                                .clickable { session.attachPendingImage(null) },
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.Close,
                                contentDescription = if (isChinese) "移除图片" else "Remove image",
                                tint = theme.bgCard,
                                modifier = Modifier.size(10.dp),
                            )
                        }
                    }
                } else if (isProcessingImage) {
                    CircularProgressIndicator(modifier = Modifier.size(18.dp), strokeWidth = 2.dp)
                }
            }
        }

        emptyInputHint?.let { hint ->
            Text(
                text = hint,
                style = MaterialTheme.typography.labelSmall,
                color = theme.warning,
                modifier = Modifier.padding(horizontal = 12.dp),
            )
        }

        // --- Bottom Floating Pill Input Bar (thumb-friendly single-hand ergonomics) ---
        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(28.dp),
            color = theme.bgCard,
            border = BorderStroke(
                width = 1.dp,
                color = if (isListening || state.isRunning) theme.accent.copy(alpha = 0.55f) else theme.border,
            ),
            shadowElevation = 8.dp,
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 8.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                IconButton(
                    onClick = {
                        photoPickerLauncher.launch(
                            PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly),
                        )
                    },
                    modifier = Modifier.size(36.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.AttachFile,
                        contentDescription = if (isChinese) "附加图片" else "Attach photo",
                        tint = theme.textSecondary,
                        modifier = Modifier.size(20.dp),
                    )
                }

                Box(
                    modifier = Modifier
                        .weight(1f)
                        .padding(horizontal = 4.dp, vertical = 6.dp),
                    contentAlignment = Alignment.CenterStart,
                ) {
                    if (inputText.isEmpty()) {
                        Text(
                            text = if (state.isRunning) {
                                if (isChinese) "运行中也可随时补充想法…" else "Add a note while working…"
                            } else {
                                AgentHumanCopy.placeholderForIsland(activeIslandName, placeholderTick, isChinese)
                            },
                            style = MaterialTheme.typography.bodyMedium,
                            color = theme.textSecondary,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    BasicTextField(
                        value = inputText,
                        onValueChange = {
                            inputText = it
                            if (it.isNotBlank()) emptyInputHint = null
                        },
                        modifier = Modifier.fillMaxWidth(),
                        maxLines = 3,
                        textStyle = MaterialTheme.typography.bodyMedium.copy(
                            color = theme.textPrimary,
                        ),
                        cursorBrush = SolidColor(theme.accent),
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
                        keyboardActions = KeyboardActions(onSend = { submitCurrent() }),
                    )
                }

                // On-device voice mic trigger
                IconButton(
                    onClick = {
                        if (isListening) {
                            voiceInput.stopListening()
                        } else {
                            when (voiceInput.checkAvailability()) {
                                VoiceInputAvailability.READY -> {
                                    voiceStartGeneration = session.draftResetTick.value
                                    voiceInput.startListening()
                                }
                                VoiceInputAvailability.PERMISSION_NEEDED ->
                                    recordAudioLauncher.launch(Manifest.permission.RECORD_AUDIO)
                                VoiceInputAvailability.UNAVAILABLE -> voiceInput.onPermissionDenied()
                            }
                        }
                    },
                    modifier = Modifier.size(36.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Mic,
                        contentDescription = if (isChinese) "语音输入" else "Voice input",
                        tint = if (isListening) theme.accent else theme.textSecondary,
                        modifier = Modifier.size(20.dp),
                    )
                }

                // Stop button when running with empty draft; Send button otherwise (supports Steering!)
                val showStop = state.isRunning && inputText.isBlank() && state.pendingImage == null
                val canSend = inputText.isNotBlank() || state.pendingImage != null
                Surface(
                    shape = CircleShape,
                    color = when {
                        showStop -> theme.textPrimary
                        canSend -> theme.accent
                        else -> theme.border.copy(alpha = 0.7f)
                    },
                    modifier = Modifier
                        .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                        .clip(CircleShape)
                        .clickable {
                            if (showStop) {
                                session.stop()
                            } else {
                                submitCurrent()
                            }
                        },
                ) {
                    Box(contentAlignment = Alignment.Center) {
                        Icon(
                            imageVector = if (showStop) Icons.Rounded.Stop else Icons.Rounded.ArrowUpward,
                            contentDescription = if (showStop) {
                                if (isChinese) "停止" else "Stop"
                            } else {
                                if (isChinese) "发送" else "Send"
                            },
                            tint = if (showStop) theme.bgCard else theme.accentFg,
                            modifier = Modifier.size(18.dp),
                        )
                    }
                }
            }
        }
    }

    if (memoryPanelOpen) {
        InjectedMemoryPanelSheet(
            entries = memoryEntries,
            isChinese = isChinese,
            onDismiss = { memoryPanelOpen = false },
            onToggle = { id, enabled ->
                memoryEntries = AgentMemoryPanel.setEnabled(memoryEntries, id, enabled)
                session.setInjectedMemoryEnabled(id, enabled)
            },
            onDelete = { id ->
                memoryEntries = AgentMemoryPanel.remove(memoryEntries, id)
                session.deleteInjectedMemory(id)
            },
            onManageAll = onManageHabits,
        )
    }
}

@Composable
private fun InlineWriteActionRow(
    card: AgentWriteActionCard,
    isChinese: Boolean,
    onView: () -> Unit,
    onUndo: () -> Unit,
) {
    val theme = LocalHolmTheme.current
    Surface(
        shape = RoundedCornerShape(10.dp),
        color = theme.bgSurface,
        border = BorderStroke(1.dp, theme.border),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 10.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Icon(
                imageVector = Icons.Rounded.CheckCircle,
                contentDescription = null,
                tint = if (card.isUndone) theme.textSecondary else theme.positive,
                modifier = Modifier.size(15.dp),
            )
            Text(
                text = card.summaryLabel,
                style = MaterialTheme.typography.labelMedium,
                color = if (card.isUndone) theme.textSecondary else theme.textPrimary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            Text(
                text = if (isChinese) "查看" else "View",
                style = MaterialTheme.typography.labelMedium.copy(fontWeight = FontWeight.SemiBold),
                color = theme.accent,
                modifier = Modifier
                    .clip(RoundedCornerShape(6.dp))
                    .clickable(onClick = onView)
                    .padding(horizontal = 6.dp, vertical = 4.dp),
            )
            if (card.isUndone) {
                Text(
                    text = if (isChinese) "已撤销" else "Undone",
                    style = MaterialTheme.typography.labelMedium,
                    color = theme.textSecondary,
                    modifier = Modifier.padding(horizontal = 4.dp, vertical = 4.dp),
                )
            } else {
                Text(
                    text = if (isChinese) "撤销" else "Undo",
                    style = MaterialTheme.typography.labelMedium.copy(fontWeight = FontWeight.SemiBold),
                    color = theme.textPrimary,
                    modifier = Modifier
                        .clip(RoundedCornerShape(6.dp))
                        .clickable(onClick = onUndo)
                        .padding(horizontal = 6.dp, vertical = 4.dp),
                )
            }
        }
    }
}
