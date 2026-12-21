package app.holm.quickcapture

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Bolt
import androidx.compose.material.icons.rounded.Close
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
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.holm_ffi.FfiHolmValue
import java.util.Locale
import java.util.TimeZone

/**
 * Single-line offline quick-capture bar for Android Jetpack Compose.
 *
 * Parses Chinese/English natural-language input through the zero-network Rust engine
 * (via [QuickCaptureEngine]) and emits a 4,000 ms [QuickCaptureUndoRequest] on save.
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
) {
    var inputText by remember(islandId, entity) { mutableStateOf("") }
    var draft by remember(islandId, entity) { mutableStateOf<QuickCaptureDraft?>(null) }
    var validation by remember(islandId, entity) { mutableStateOf<QuickCaptureValidationResult?>(null) }
    var errorText by remember(islandId, entity) { mutableStateOf<String?>(null) }
    var isAiParsing by remember(islandId, entity) { mutableStateOf(false) }
    var aiParseSeq by remember(islandId, entity) { mutableLongStateOf(0L) }
    var aiParseJob by remember(islandId, entity) { mutableStateOf<Job?>(null) }
    val scope = rememberCoroutineScope()

    fun cancelAiParse() {
        aiParseSeq += 1L
        aiParseJob?.cancel()
        aiParseJob = null
        isAiParsing = false
    }

    DisposableEffect(islandId, entity) {
        onDispose {
            cancelAiParse()
        }
    }

    LaunchedEffect(inputText, islandId, entity) {
        cancelAiParse()
        val trimmed = inputText.trim()
        errorText = null
        if (trimmed.isEmpty()) {
            draft = null
            validation = null
            return@LaunchedEffect
        }
        delay(QuickCaptureConstants.PREVIEW_DEBOUNCE_MS)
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

    val canSave = draft?.isReadyToSave == true && (validation?.valid ?: true)

    fun submitCurrent() {
        val trimmed = inputText.trim()
        if (trimmed.isEmpty()) return
        val currentDraft = draft ?: return
        val currentValidation = validation
        if (!currentDraft.isReadyToSave || currentValidation?.valid == false) {
            onOpenForm?.invoke(currentValidation?.sanitizedFields ?: currentDraft.fields)
            return
        }
        val payload = currentValidation?.sanitizedFields ?: currentDraft.fields
        val undoRequest = QuickCaptureUndoRequest.saved(summary = trimmed, isChinese = isChinese)
        onSave(payload, undoRequest)
        inputText = ""
        draft = null
        validation = null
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
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.Bolt,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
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
                                text = QuickCaptureCopy.placeholder(islandName, fieldKeys, isChinese),
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1,
                            )
                        }
                        innerTextField()
                    },
                )

                if (inputText.isNotEmpty()) {
                    IconButton(onClick = {
                        cancelAiParse()
                        inputText = ""
                        draft = null
                        validation = null
                        errorText = null
                    }) {
                        Icon(
                            imageVector = Icons.Rounded.Close,
                            contentDescription = QuickCaptureCopy.clearDescription(isChinese),
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }

                Button(
                    onClick = { submitCurrent() },
                    enabled = canSave,
                ) {
                    Text(QuickCaptureCopy.saveButton(isChinese))
                }
            }
        }

        val activeDraft = draft
        if (activeDraft != null && inputText.isNotBlank()) {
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
                            val trimmed = inputText.trim()
                            if (trimmed.isEmpty()) return@TextButton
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
                            else "Log to \"${altIsland.second}\" →"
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
            val currentError = errorText
            if (currentError != null) {
                Text(
                    text = currentError,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.error,
                )
            } else if (warningHint == null && activeDraft.missingRequired.isEmpty() && activeDraft.isLowConfidence) {
                Text(
                    text = if (onAiParse != null) {
                        QuickCaptureCopy.lowConfidenceHint(isChinese)
                    } else if (isChinese) {
                        "未配置模型，当前使用纯离线解析"
                    } else {
                        "No AI model configured — using offline parsing"
                    },
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        } else if (errorText != null) {
            Text(
                text = errorText.orEmpty(),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.error,
            )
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
