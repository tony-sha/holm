package app.holm.quickcapture

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Bolt
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.holm_ffi.FfiHolmValue
import uniffi.holm_ffi.FfiLocalQaAnswer
import uniffi.holm_ffi.FfiTalkIntentResult
import uniffi.holm_ffi.FfiTalkMode
import java.util.Locale
import java.util.TimeZone

/**
 * Unified Talk-to-Your-Island entry bar (`[ 记 | 问 | 塑 ]`) for Android Jetpack Compose.
 *
 * - Default mode follows offline Rust `classifyTalkIntent` (<0.5ms, zero network).
 * - Manually tapping `记` / `问` / `塑` locks that mode until cleared or toggled again.
 * - Question/stat words strictly block direct DB writes; ambiguous inputs (`score < 0.62`)
 *   surface dual-choice capsules `[ 作为记录保存 ]` / `[ 仅查询统计 ]`.
 * - Log commits emit a 4,000 ms [QuickCaptureUndoRequest]; layout tweaks use
 *   [QuickCaptureConstants.LAYOUT_UNDO_DURATION_MS] (5,000 ms).
 */
@Composable
fun QuickCaptureBar(
    islandId: String,
    entity: String,
    engine: QuickCaptureEngine,
    modifier: Modifier = Modifier,
    islandName: String? = null,
    fieldKeys: Set<String> = emptySet(),
    availableIslands: List<Pair<String, String>> = emptyList(),
    isChinese: Boolean = Locale.getDefault().language.startsWith("zh"),
    onSave: (Map<String, FfiHolmValue>, QuickCaptureUndoRequest) -> Unit,
    onOpenForm: ((Map<String, FfiHolmValue>) -> Unit)? = null,
    onSwitchIsland: ((String) -> Unit)? = null,
    onAiParse: (suspend (String) -> Map<String, FfiHolmValue>?)? = null,
    talkEngine: TalkEngine? = null,
    onShape: ((String) -> Unit)? = null,
    onPolishAnswer: (suspend (TalkPolishPayload) -> String?)? = null,
) {
    val activeTalkEngine = talkEngine ?: (engine as? TalkEngine)
    var inputText by remember(islandId, entity) { mutableStateOf("") }
    var lockedMode by remember(islandId, entity) { mutableStateOf<FfiTalkMode?>(null) }
    var intentResult by remember(islandId, entity) { mutableStateOf<FfiTalkIntentResult?>(null) }
    var showAmbiguousChoices by remember(islandId, entity) { mutableStateOf(false) }
    var qaAnswer by remember(islandId, entity) { mutableStateOf<FfiLocalQaAnswer?>(null) }
    var polishedHeadline by remember(islandId, entity) { mutableStateOf<String?>(null) }
    var isQuerying by remember(islandId, entity) { mutableStateOf(false) }
    var isPolishing by remember(islandId, entity) { mutableStateOf(false) }
    var draft by remember(islandId, entity) { mutableStateOf<QuickCaptureDraft?>(null) }
    var validation by remember(islandId, entity) { mutableStateOf<QuickCaptureValidationResult?>(null) }
    var errorText by remember(islandId, entity) { mutableStateOf<String?>(null) }
    var isAiParsing by remember(islandId, entity) { mutableStateOf(false) }
    var aiParseSeq by remember(islandId, entity) { mutableLongStateOf(0L) }
    var aiParseJob by remember(islandId, entity) { mutableStateOf<Job?>(null) }
    val scope = rememberCoroutineScope()

    val effectiveMode = lockedMode ?: intentResult?.mode ?: FfiTalkMode.LOG
    val isCurrentlyAmbiguous = lockedMode == null &&
        intentResult?.let { TalkIntentGuards.shouldShowAmbiguousChoices(it) } == true

    fun cancelAiParse() {
        aiParseSeq += 1L
        aiParseJob?.cancel()
        aiParseJob = null
        isAiParsing = false
    }

    fun clearAll() {
        cancelAiParse()
        inputText = ""
        lockedMode = null
        intentResult = null
        showAmbiguousChoices = false
        qaAnswer = null
        polishedHeadline = null
        draft = null
        validation = null
        errorText = null
    }

    DisposableEffect(islandId, entity) {
        onDispose {
            cancelAiParse()
        }
    }

    LaunchedEffect(inputText, lockedMode, islandId, entity) {
        cancelAiParse()
        val trimmed = inputText.trim()
        errorText = null
        qaAnswer = null
        polishedHeadline = null
        showAmbiguousChoices = false
        // Clear stale draft, validation, and intent immediately before debounce delay (Review-P1-1).
        draft = null
        validation = null
        intentResult = null
        if (trimmed.isEmpty()) {
            return@LaunchedEffect
        }
        delay(QuickCaptureConstants.PREVIEW_DEBOUNCE_MS)

        if (activeTalkEngine != null) {
            val classified = try {
                withContext(Dispatchers.IO) {
                    activeTalkEngine.classifyTalkIntent(islandId, trimmed, lockedMode)
                }
            } catch (err: CancellationException) {
                throw err
            } catch (_: Throwable) {
                // Fail closed: never fall through to LOG auto-save on classifier exception (P1-2).
                draft = null
                validation = null
                intentResult = null
                showAmbiguousChoices = true
                errorText = if (isChinese) {
                    "暂时无法识别意图，已安全暂停写入，请手动选择「记一笔」或「仅统计查询」。"
                } else {
                    "Could not confirm your intent right now — nothing was saved. Please pick Log or Ask."
                }
                return@LaunchedEffect
            }
            intentResult = classified
            if (classified.mode != FfiTalkMode.LOG || TalkIntentGuards.shouldShowAmbiguousChoices(classified)) {
                draft = null
                validation = null
                return@LaunchedEffect
            }
        }

        val nowMs = System.currentTimeMillis()
        val tzOffsetSecs = TimeZone.getDefault().getOffset(nowMs) / 1000
        runCatching {
            withContext(Dispatchers.IO) {
                val parsed = engine.parseQuickCapture(islandId, entity, trimmed, nowMs, tzOffsetSecs)
                val checked = engine.validateQuickCaptureDraft(
                    islandId = islandId,
                    entity = entity,
                    draftFields = parsed.fields,
                    nowMs = nowMs,
                    tzOffsetSecs = tzOffsetSecs,
                )
                parsed to checked
            }
        }.onSuccess { (parsed, checked) ->
            draft = parsed
            validation = checked
        }.onFailure { err ->
            if (err !is CancellationException) {
                errorText = err.message ?: if (isChinese) "解析失败，请稍后重试" else "Could not parse input"
            }
        }
    }

    fun runLocalQa(question: String) {
        val te = activeTalkEngine ?: run {
            errorText = if (isChinese) "当前暂无法执行本机统计查询" else "Local summary is unavailable right now"
            return
        }
        isQuerying = true
        polishedHeadline = null
        errorText = null
        scope.launch {
            val nowMs = System.currentTimeMillis()
            val tzOffsetSecs = TimeZone.getDefault().getOffset(nowMs) / 1000
            runCatching {
                withContext(Dispatchers.IO) {
                    te.answerLocalDataQuestion(islandId, question, nowMs, tzOffsetSecs)
                }
            }.onSuccess { answer ->
                if (inputText.trim() == question) {
                    qaAnswer = answer
                }
            }.onFailure { err ->
                if (err !is CancellationException) {
                    errorText = err.message ?: if (isChinese) "统计查询失败" else "Local query failed"
                }
            }
            isQuerying = false
        }
    }

    fun commitLogDraft(trimmed: String) {
        val currentDraft = draft ?: return
        if (!TalkIntentGuards.canCommitLogDraft(currentDraft.rawInput, trimmed, intentResult)) {
            return
        }
        val currentValidation = validation
        if (!currentDraft.isReadyToSave || currentValidation?.valid == false) {
            onOpenForm?.invoke(currentValidation?.sanitizedFields ?: currentDraft.fields)
            return
        }
        val payload = currentValidation?.sanitizedFields ?: currentDraft.fields
        val undoRequest = QuickCaptureUndoRequest.saved(summary = trimmed, isChinese = isChinese)
        onSave(payload, undoRequest)
        clearAll()
    }

    fun submitCurrent() {
        val trimmed = inputText.trim()
        if (trimmed.isEmpty()) return
        // Re-classify synchronously against the exact submitted text before dispatching (Review-P1-1 / P1-2).
        val latestIntent = if (activeTalkEngine != null) {
            try {
                activeTalkEngine.classifyTalkIntent(islandId, trimmed, lockedMode)
                    .also { intentResult = it }
            } catch (_: Throwable) {
                // Fail closed: never default to LOG on classifier error (P1-2).
                draft = null
                validation = null
                intentResult = null
                showAmbiguousChoices = true
                errorText = if (isChinese) {
                    "暂时无法识别意图，已安全暂停写入，请手动选择「记一笔」或「仅统计查询」。"
                } else {
                    "Could not confirm your intent right now — nothing was saved. Please pick Log or Ask."
                }
                return
            }
        } else {
            intentResult
        }
        if (latestIntent != null && TalkIntentGuards.shouldShowAmbiguousChoices(latestIntent)) {
            draft = null
            validation = null
            showAmbiguousChoices = true
            return
        }
        val mode = lockedMode ?: latestIntent?.mode ?: effectiveMode
        when (mode) {
            FfiTalkMode.ASK -> {
                draft = null
                validation = null
                runLocalQa(trimmed)
            }
            FfiTalkMode.SHAPE -> onShape?.invoke(trimmed)
            FfiTalkMode.LOG -> {
                if (latestIntent != null && TalkIntentGuards.blocksDirectWrite(latestIntent)) {
                    draft = null
                    validation = null
                    showAmbiguousChoices = true
                    return
                }
                commitLogDraft(trimmed)
            }
        }
    }

    val canSubmit = inputText.isNotBlank() && !isQuerying && when {
        showAmbiguousChoices || isCurrentlyAmbiguous -> true
        effectiveMode == FfiTalkMode.ASK -> activeTalkEngine != null
        effectiveMode == FfiTalkMode.SHAPE -> onShape != null
        else -> draft?.isReadyToSave == true && (validation?.valid ?: true)
    }

    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(14.dp),
            color = MaterialTheme.colorScheme.surfaceContainerHigh,
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 10.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                TalkModeChipStrip(
                    effectiveMode = effectiveMode,
                    lockedMode = lockedMode,
                    isChinese = isChinese,
                    onToggle = { mode ->
                        lockedMode = TalkIntentGuards.toggledLock(lockedMode, mode)
                        showAmbiguousChoices = false
                        qaAnswer = null
                        polishedHeadline = null
                    },
                )

                BasicTextField(
                    value = inputText,
                    onValueChange = { value ->
                        inputText = value.take(QuickCaptureConstants.MAX_INPUT_CHARS)
                    },
                    modifier = Modifier.weight(1f),
                    singleLine = true,
                    textStyle = MaterialTheme.typography.bodyMedium.copy(
                        color = MaterialTheme.colorScheme.onSurface,
                    ),
                    cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { submitCurrent() }),
                    decorationBox = { innerTextField ->
                        if (inputText.isEmpty()) {
                            Text(
                                text = TalkCopy.placeholder(lockedMode, islandName, fieldKeys, isChinese),
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        innerTextField()
                    },
                )

                if (inputText.isNotEmpty()) {
                    IconButton(onClick = { clearAll() }) {
                        Icon(
                            imageVector = Icons.Rounded.Close,
                            contentDescription = QuickCaptureCopy.clearDescription(isChinese),
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }

                Button(
                    onClick = { submitCurrent() },
                    enabled = canSubmit,
                ) {
                    Text(TalkCopy.submitTitle(effectiveMode, isChinese))
                }
            }
        }

        val trimmed = inputText.trim()
        val activeQa = qaAnswer
        val activeDraft = draft
        if (trimmed.isNotEmpty()) {
            when {
                showAmbiguousChoices || isCurrentlyAmbiguous -> {
                    AmbiguousChoiceRow(
                        reason = if (isChinese) {
                            intentResult?.reasonZh?.takeIf { !it.contains("置信度") }
                                ?: "不确定是记一笔还是提问，请选择（不会自动写入）："
                        } else {
                            intentResult?.reasonEn?.takeIf { !it.contains("confidence", ignoreCase = true) }
                                ?: "Not sure whether to log or ask — choose one (nothing saved yet):"
                        },
                        isChinese = isChinese,
                        onSaveAsRecord = {
                            showAmbiguousChoices = false
                            lockedMode = FfiTalkMode.LOG
                            commitLogDraft(trimmed)
                        },
                        onQueryOnly = {
                            showAmbiguousChoices = false
                            lockedMode = FfiTalkMode.ASK
                            runLocalQa(trimmed)
                        },
                    )
                }

                activeQa != null -> {
                    LocalQaAnswerCard(
                        answer = activeQa,
                        polishedHeadline = polishedHeadline,
                        isChinese = isChinese,
                        isPolishing = isPolishing,
                        onPolish = if (onPolishAnswer != null) {
                            {
                                isPolishing = true
                                val sanitized = TalkPolishPayload.sanitized(activeQa, isChinese)
                                scope.launch {
                                    val result = runCatching { onPolishAnswer(sanitized) }.getOrNull()
                                    if (!result.isNullOrBlank()) {
                                        polishedHeadline = result
                                    }
                                    isPolishing = false
                                }
                            }
                        } else {
                            null
                        },
                    )
                }

                effectiveMode == FfiTalkMode.SHAPE -> {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        QuickCaptureChip(
                            text = TalkCopy.instantPreviewBadge(isChinese),
                            highlighted = true,
                        )
                        Text(
                            text = if (isChinese) {
                                intentResult?.reasonZh ?: "仅打开实时预览，不会直接修改现有内容"
                            } else {
                                intentResult?.reasonEn ?: "Opens live preview without editing saved data"
                            },
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.weight(1f),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        if (onShape != null) {
                            TextButton(onClick = { onShape(trimmed) }) {
                                Text(if (isChinese) "打开预览" else "Open Preview")
                            }
                        }
                    }
                }

                effectiveMode == FfiTalkMode.ASK -> {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        QuickCaptureChip(text = TalkCopy.localOnlyBadge(isChinese), highlighted = true)
                        Text(
                            text = if (isChinese) {
                                "按回车在本机安全统计，不会写入记录"
                            } else {
                                "Press Done to run a local summary (never saves a record)"
                            },
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }

                activeDraft != null -> {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .horizontalScroll(rememberScrollState()),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        QuickCaptureChip(
                            text = activeDraft.source.badgeTitle(isChinese),
                            highlighted = true,
                        )
                        activeDraft.fields.entries
                            .filter { QuickCaptureCopy.isDisplayableFieldValue(it.value) }
                            .sortedBy { it.key }
                            .forEach { (key, value) ->
                                val labelMap = if (isChinese) activeDraft.fieldLabels else activeDraft.fieldLabelsEn
                                val label = labelMap[key]?.takeIf { it.isNotBlank() }
                                    ?: QuickCaptureCopy.friendlyFieldLabel(key, isChinese)
                                QuickCaptureChip(
                                    text = "$label: ${QuickCaptureCopy.formatValue(value, isChinese)}",
                                )
                            }
                        if ((activeDraft.isLowConfidence || activeDraft.missingRequired.isNotEmpty()) && onAiParse != null) {
                            TextButton(
                                enabled = !isAiParsing,
                                onClick = {
                                    cancelAiParse()
                                    val seq = aiParseSeq
                                    val capturedDraft = activeDraft
                                    isAiParsing = true
                                    errorText = null
                                    aiParseJob = scope.launch {
                                        try {
                                            val parsed = try {
                                                onAiParse(trimmed)
                                            } catch (ce: CancellationException) {
                                                throw ce
                                            } catch (_: Throwable) {
                                                null
                                            }
                                            if (seq != aiParseSeq || inputText.trim() != trimmed) return@launch
                                            if (parsed != null && parsed.isNotEmpty()) {
                                                val nowMs = System.currentTimeMillis()
                                                val tzOffsetSecs = TimeZone.getDefault().getOffset(nowMs) / 1000
                                                val checked = withContext(Dispatchers.IO) {
                                                    runCatching {
                                                        engine.validateQuickCaptureDraft(
                                                            islandId = islandId,
                                                            entity = entity,
                                                            draftFields = parsed,
                                                            nowMs = nowMs,
                                                            tzOffsetSecs = tzOffsetSecs,
                                                        )
                                                    }.getOrNull()
                                                }
                                                if (seq != aiParseSeq || inputText.trim() != trimmed) return@launch
                                                if (checked != null && checked.valid) {
                                                    draft = capturedDraft.copy(
                                                        fields = checked.sanitizedFields,
                                                        confidence = 0.88,
                                                        missingRequired = emptyList(),
                                                        warnings = emptyList(),
                                                        source = QuickCaptureSource.ON_DEVICE_AI,
                                                    )
                                                    validation = checked
                                                } else {
                                                    errorText = if (isChinese) "模型结果未通过字段校验，已保留离线解析结果"
                                                    else "AI draft did not match this island's fields — kept offline result"
                                                }
                                            } else {
                                                errorText = if (isChinese) "AI 解析未成功，已保留离线解析结果"
                                                else "AI parsing failed — kept offline result"
                                            }
                                        } finally {
                                            if (seq == aiParseSeq) {
                                                isAiParsing = false
                                                aiParseJob = null
                                            }
                                        }
                                    }
                                },
                            ) {
                                Text(if (isAiParsing) (if (isChinese) "解析中…" else "Parsing…") else (if (isChinese) "✨ AI 语义解析" else "✨ AI Parse"))
                            }
                        }
                        val altIsland = QuickCaptureCopy.suggestAlternativeIslandId(
                            input = inputText,
                            currentIslandId = islandId,
                            warnings = activeDraft.warnings,
                            islands = availableIslands,
                        )
                        if (altIsland != null && onSwitchIsland != null && (activeDraft.isLowConfidence || activeDraft.warnings.isNotEmpty())) {
                            TextButton(onClick = { onSwitchIsland(altIsland.first) }) {
                                Text(
                                    if (isChinese) "改记到『${altIsland.second}』→"
                                    else "Log to \"${altIsland.second}\" →",
                                )
                            }
                        }
                        if (activeDraft.missingRequired.isNotEmpty()) {
                            val labelMap = if (isChinese) activeDraft.fieldLabels else activeDraft.fieldLabelsEn
                            val friendlyMissing = activeDraft.missingRequired.map { k ->
                                labelMap[k]?.takeIf { it.isNotBlank() } ?: QuickCaptureCopy.friendlyFieldLabel(k, isChinese)
                            }
                            QuickCaptureChip(
                                text = QuickCaptureCopy.missingHint(friendlyMissing, isChinese),
                                warning = true,
                            )
                        } else if (activeDraft.isLowConfidence && onOpenForm != null) {
                            TextButton(onClick = { onOpenForm(activeDraft.fields) }) {
                                Text(if (isChinese) "去表单细改" else "Review in Form")
                            }
                        }
                    }
                    val warningHint = activeDraft.warnings.firstOrNull()
                    if (warningHint != null) {
                        Text(
                            text = warningHint,
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    if (errorText == null && warningHint == null && activeDraft.missingRequired.isEmpty() && activeDraft.isLowConfidence) {
                        Text(
                            text = if (onAiParse != null) {
                                QuickCaptureCopy.lowConfidenceHint(isChinese)
                            } else if (isChinese) {
                                "离线快捷模式可用，连接模型可开启智能补全"
                            } else {
                                "Offline quick mode — connect a model for smart suggestions"
                            },
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        }

        val currentError = errorText
        if (currentError != null) {
            Text(
                text = currentError,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.error,
            )
        }
    }
}

@Composable
private fun TalkModeChipStrip(
    effectiveMode: FfiTalkMode,
    lockedMode: FfiTalkMode?,
    isChinese: Boolean,
    onToggle: (FfiTalkMode) -> Unit,
) {
    Surface(
        shape = RoundedCornerShape(999.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHighest,
    ) {
        Row(
            modifier = Modifier.padding(2.dp),
            horizontalArrangement = Arrangement.spacedBy(2.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            listOf(FfiTalkMode.LOG, FfiTalkMode.ASK, FfiTalkMode.SHAPE).forEach { mode ->
                val selected = effectiveMode == mode
                val locked = lockedMode == mode
                val bg = when {
                    selected && locked -> MaterialTheme.colorScheme.primaryContainer
                    selected -> MaterialTheme.colorScheme.secondaryContainer
                    else -> MaterialTheme.colorScheme.surfaceContainerHighest
                }
                val fg = when {
                    selected && locked -> MaterialTheme.colorScheme.onPrimaryContainer
                    selected -> MaterialTheme.colorScheme.onSecondaryContainer
                    else -> MaterialTheme.colorScheme.onSurfaceVariant
                }
                Row(
                    modifier = Modifier
                        .clip(RoundedCornerShape(999.dp))
                        .background(bg)
                        .clickable { onToggle(mode) }
                        .padding(horizontal = 7.dp, vertical = 3.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    Text(
                        text = TalkCopy.chipTitle(mode, isChinese),
                        style = MaterialTheme.typography.labelSmall.copy(
                            fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                        ),
                        color = fg,
                    )
                    if (locked) {
                        Icon(
                            imageVector = Icons.Rounded.Lock,
                            contentDescription = null,
                            tint = fg,
                            modifier = Modifier.size(10.dp),
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun AmbiguousChoiceRow(
    reason: String,
    isChinese: Boolean,
    onSaveAsRecord: () -> Unit,
    onQueryOnly: () -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(
            text = reason,
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.weight(1f),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        TextButton(onClick = onSaveAsRecord) {
            Text(TalkCopy.saveAsRecordChoice(isChinese))
        }
        TextButton(onClick = onQueryOnly) {
            Text(TalkCopy.queryOnlyChoice(isChinese))
        }
    }
}

@Composable
private fun LocalQaAnswerCard(
    answer: FfiLocalQaAnswer,
    polishedHeadline: String?,
    isChinese: Boolean,
    isPolishing: Boolean,
    onPolish: (() -> Unit)?,
) {
    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(10.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHighest.copy(alpha = 0.65f),
    ) {
        Column(
            modifier = Modifier.padding(10.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                QuickCaptureChip(text = TalkCopy.localOnlyBadge(isChinese), highlighted = true)
                Text(
                    text = answer.timeWindowLabel,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(modifier = Modifier.weight(1f))
                if (onPolish != null) {
                    TextButton(onClick = onPolish, enabled = !isPolishing) {
                        Icon(
                            imageVector = Icons.Rounded.AutoAwesome,
                            contentDescription = null,
                            modifier = Modifier.size(14.dp),
                        )
                        Spacer(modifier = Modifier.width(4.dp))
                        Text(
                            if (isPolishing) {
                                if (isChinese) "润色中…" else "Polishing…"
                            } else {
                                TalkCopy.polishAnswerButton(isChinese)
                            },
                        )
                    }
                }
            }

            Text(
                text = polishedHeadline ?: if (isChinese) answer.headlineZh else answer.headlineEn,
                style = MaterialTheme.typography.bodySmall.copy(fontWeight = FontWeight.SemiBold),
                color = MaterialTheme.colorScheme.onSurface,
            )

            if (answer.breakdown.isNotEmpty()) {
                val maxVal = answer.breakdown.maxOfOrNull { it.value.coerceAtLeast(0.0) } ?: 1.0
                answer.breakdown.take(5).forEach { item ->
                    val ratio = if (maxVal > 0.0) (item.value / maxVal).coerceIn(0.0, 1.0).toFloat() else 0f
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            text = item.label,
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.width(72.dp),
                        )
                        Box(
                            modifier = Modifier
                                .weight(1f)
                                .height(6.dp)
                                .clip(RoundedCornerShape(3.dp))
                                .background(MaterialTheme.colorScheme.surfaceVariant),
                        ) {
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth(ratio.coerceAtLeast(0.04f))
                                    .height(6.dp)
                                    .clip(RoundedCornerShape(3.dp))
                                    .background(MaterialTheme.colorScheme.primary.copy(alpha = 0.7f)),
                            )
                        }
                        val unitSuffix = answer.unit?.let { " $it" } ?: ""
                        Text(
                            text = TalkCopy.formatCleanNumber(item.value) + unitSuffix,
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurface,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun QuickCaptureChip(
    text: String,
    highlighted: Boolean = false,
    warning: Boolean = false,
) {
    val containerColor = when {
        warning -> MaterialTheme.colorScheme.errorContainer
        highlighted -> MaterialTheme.colorScheme.primaryContainer
        else -> MaterialTheme.colorScheme.surfaceContainerHighest
    }
    val contentColor = when {
        warning -> MaterialTheme.colorScheme.onErrorContainer
        highlighted -> MaterialTheme.colorScheme.onPrimaryContainer
        else -> MaterialTheme.colorScheme.onSurfaceVariant
    }
    Surface(
        shape = RoundedCornerShape(999.dp),
        color = containerColor,
    ) {
        Text(
            text = text,
            modifier = Modifier.padding(horizontal = 8.dp, vertical = 3.dp),
            style = MaterialTheme.typography.labelSmall.copy(
                fontWeight = if (highlighted || warning) FontWeight.SemiBold else FontWeight.Normal,
            ),
            color = contentColor,
        )
    }
}
