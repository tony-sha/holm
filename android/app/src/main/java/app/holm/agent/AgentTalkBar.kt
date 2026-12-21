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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.holm.theme.LocalHolmTheme
import app.holm.ui.HolmReducedMotion
import app.holm.ui.rememberHolmReducedMotion
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.Locale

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
    activeIslandName: String?,
    isModelConfigured: Boolean,
    onOpenModelSettings: () -> Unit,
    onNavigateToIsland: (String) -> Unit,
    onRequestExportFileTarget: (AgentPendingConfirmation) -> Unit,
    modifier: Modifier = Modifier,
    isChinese: Boolean = Locale.getDefault().language.startsWith("zh"),
) {
    val state by session.state.collectAsState()
    val theme = LocalHolmTheme.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val keyboard = LocalSoftwareKeyboardController.current
    val reduceMotion = rememberHolmReducedMotion()
    val animMs = HolmReducedMotion.durationMillis(180, reduceMotion)

    var inputText by remember { mutableStateOf("") }
    var placeholderTick by remember(activeIslandName) { mutableIntStateOf(0) }
    var isProcessingImage by remember { mutableStateOf(false) }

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

    LaunchedEffect(voiceState) {
        when (val vs = voiceState) {
            is VoiceInputState.Result -> {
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
            voiceInput.startListening()
        } else {
            voiceInput.onPermissionDenied()
        }
    }

    val photoPickerLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.PickVisualMedia(),
    ) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        isProcessingImage = true
        scope.launch {
            val prepared = withContext(Dispatchers.IO) {
                AgentImageResizer.readAndPrepare(context, uri)
            }
            isProcessingImage = false
            prepared.onSuccess { img ->
                session.attachPendingImage(img)
            }
        }
    }

    fun submitCurrent() {
        val trimmed = inputText.trim()
        if (trimmed.isEmpty() && state.pendingImage == null) return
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
                            qa.miniWidget?.let { widget ->
                                MiniWidgetBubble(
                                    widget = widget,
                                    onPinClick = { session.pinMiniWidget(it) },
                                    isChinese = isChinese,
                                )
                            }
                        }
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

        // --- Focus chip ("正在聊：...") + Pending Image thumbnail ---
        val focused = state.focusedBlock
        val pendingImage = state.pendingImage
        if (focused != null || pendingImage != null || isProcessingImage) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (focused != null) {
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
                                text = focused.label.take(24),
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
                        onValueChange = { inputText = it },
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
                                VoiceInputAvailability.READY -> voiceInput.startListening()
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
                        .size(36.dp)
                        .clip(CircleShape)
                        .clickable(enabled = showStop || canSend) {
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
}
