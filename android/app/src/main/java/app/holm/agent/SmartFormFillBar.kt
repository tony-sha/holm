package app.holm.agent

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Undo
import androidx.compose.material.icons.rounded.AttachFile
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.holm.primitives.SmartFormFillOutcome
import app.holm.theme.LocalHolmTheme
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.holm_ffi.FfiHolmValue
import uniffi.holm_ffi.FfiSmartFormMode
import java.util.Locale

/**
 * Callback contract injected into `ArenaRenderer` forms so `HolmFormView` stays decoupled
 * from networking and Keystore secrets.
 */
data class SmartFormFillProvider(
    val isModelConfigured: Boolean,
    val onOpenModelSettings: () -> Unit,
    val fill: suspend (
        entity: String,
        mode: FfiSmartFormMode,
        userText: String,
        currentValues: Map<String, FfiHolmValue>,
        attachedImage: AgentPendingImage?,
    ) -> SmartFormFillOutcome,
)

/**
 * Minimal noise-free smart form fill bar mounted atop `FfiFlatNodeKind.Form` (Design v3 §3.6 & §5.3):
 * - Top row: `[ 一句话智能填表… ] [ 📎 ] [ 填充 ]`
 * - Top-right `✨ 补全空项` appears softly ONLY when there is >= 1 manual field AND >= 1 empty field
 * - Footer summarizes filled & estimated counts + one-tap `撤销填充`
 * - Never auto-submits, never silently reads clipboard
 * - Quiet offline fallback when no model is configured (no red error boxes)
 */
@Composable
fun SmartFormFillBar(
    entity: String,
    hasManualValue: Boolean,
    hasEmptyField: Boolean,
    currentValues: Map<String, FfiHolmValue>,
    provider: SmartFormFillProvider,
    lastSummary: SmartFormBarSummary?,
    onResult: (SmartFormFillOutcome, AgentPendingImage?) -> Unit,
    onUndo: () -> Unit,
    modifier: Modifier = Modifier,
    isChinese: Boolean = Locale.getDefault().language.startsWith("zh"),
) {
    val theme = LocalHolmTheme.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    var inputText by remember(entity) { mutableStateOf("") }
    var isFilling by remember(entity) { mutableStateOf(false) }
    var showConnectHint by remember(entity) { mutableStateOf(false) }

    fun triggerFill(mode: FfiSmartFormMode, text: String, image: AgentPendingImage?) {
        if (isFilling) return
        if (!provider.isModelConfigured && mode == FfiSmartFormMode.FROM_IMAGE) {
            showConnectHint = true
            return
        }
        isFilling = true
        scope.launch {
            val outcome = runCatching {
                provider.fill(entity, mode, text.trim(), currentValues, image)
            }.getOrNull()
            isFilling = false
            if (outcome != null) {
                if (outcome.isOfflineFallback && !provider.isModelConfigured) {
                    showConnectHint = true
                }
                onResult(outcome, image)
                if (mode == FfiSmartFormMode.FROM_TEXT && !outcome.isOfflineFallback) {
                    inputText = ""
                }
            }
        }
    }

    val photoPicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.PickVisualMedia(),
    ) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        isFilling = true
        scope.launch {
            val img = withContext(Dispatchers.IO) {
                AgentImageResizer.readAndPrepare(context, uri).getOrNull()
            }
            isFilling = false
            if (img != null) {
                triggerFill(FfiSmartFormMode.FROM_IMAGE, inputText, img)
            }
        }
    }

    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        if (hasManualValue && hasEmptyField) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.End,
            ) {
                Surface(
                    shape = RoundedCornerShape(999.dp),
                    color = theme.accent.copy(alpha = 0.12f),
                    border = BorderStroke(1.dp, theme.accent.copy(alpha = 0.35f)),
                    modifier = Modifier.clickable(enabled = !isFilling) {
                        triggerFill(FfiSmartFormMode.COMPLETE_EMPTY, inputText, null)
                    },
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.AutoAwesome,
                            contentDescription = null,
                            tint = theme.accent,
                            modifier = Modifier.size(13.dp),
                        )
                        Text(
                            text = if (isChinese) "补全空项" else "Complete empty",
                            style = MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.SemiBold),
                            color = theme.accent,
                        )
                    }
                }
            }
        }

        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(12.dp),
            color = theme.bgSurface,
            border = BorderStroke(1.dp, theme.border),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 8.dp, vertical = 5.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .padding(horizontal = 4.dp, vertical = 4.dp),
                    contentAlignment = Alignment.CenterStart,
                ) {
                    if (inputText.isEmpty()) {
                        Text(
                            text = if (isChinese) "一句话智能填表…" else "Describe to fill form…",
                            style = MaterialTheme.typography.bodySmall,
                            color = theme.textSecondary,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    BasicTextField(
                        value = inputText,
                        onValueChange = { inputText = it },
                        modifier = Modifier.fillMaxWidth(),
                        singleLine = true,
                        textStyle = MaterialTheme.typography.bodySmall.copy(color = theme.textPrimary),
                        cursorBrush = SolidColor(theme.accent),
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                        keyboardActions = KeyboardActions(
                            onDone = {
                                if (inputText.isNotBlank()) {
                                    triggerFill(FfiSmartFormMode.FROM_TEXT, inputText, null)
                                }
                            },
                        ),
                    )
                }

                IconButton(
                    onClick = {
                        photoPicker.launch(
                            PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly),
                        )
                    },
                    enabled = !isFilling,
                    modifier = Modifier.size(30.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.AttachFile,
                        contentDescription = if (isChinese) "拍照识图填表" else "Fill from photo",
                        tint = theme.textSecondary,
                        modifier = Modifier.size(16.dp),
                    )
                }

                if (isFilling) {
                    CircularProgressIndicator(
                        modifier = Modifier
                            .padding(horizontal = 8.dp)
                            .size(16.dp),
                        strokeWidth = 2.dp,
                        color = theme.accent,
                    )
                } else {
                    Text(
                        text = if (isChinese) "填充" else "Fill",
                        style = MaterialTheme.typography.labelMedium.copy(fontWeight = FontWeight.SemiBold),
                        color = if (inputText.isNotBlank()) theme.accent else theme.textSecondary,
                        modifier = Modifier
                            .clip(RoundedCornerShape(8.dp))
                            .clickable(enabled = inputText.isNotBlank()) {
                                triggerFill(FfiSmartFormMode.FROM_TEXT, inputText, null)
                            }
                            .padding(horizontal = 8.dp, vertical = 5.dp),
                    )
                }
            }
        }

        if (lastSummary != null) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(8.dp))
                    .background(theme.bgSurface.copy(alpha = 0.7f))
                    .padding(horizontal = 8.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    text = lastSummary.message(isChinese),
                    style = MaterialTheme.typography.labelSmall,
                    color = theme.textSecondary,
                    modifier = Modifier.weight(1f),
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                Row(
                    modifier = Modifier
                        .clip(RoundedCornerShape(6.dp))
                        .clickable { onUndo() }
                        .padding(horizontal = 6.dp, vertical = 2.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(3.dp),
                ) {
                    Icon(
                        imageVector = Icons.AutoMirrored.Rounded.Undo,
                        contentDescription = null,
                        tint = theme.accent,
                        modifier = Modifier.size(13.dp),
                    )
                    Text(
                        text = if (isChinese) "撤销填充" else "Undo fill",
                        style = MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.SemiBold),
                        color = theme.accent,
                    )
                }
            }
        }

        if (showConnectHint && !provider.isModelConfigured) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(8.dp))
                    .background(theme.accent.copy(alpha = 0.08f))
                    .padding(horizontal = 10.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    text = if (isChinese) "当前已使用离线快速填充，连接模型可开启智能估算。" else "Offline quick fill active. Connect a model for smart estimates.",
                    style = MaterialTheme.typography.labelSmall,
                    color = theme.textSecondary,
                    modifier = Modifier.weight(1f),
                )
                TextButton(
                    onClick = {
                        showConnectHint = false
                        provider.onOpenModelSettings()
                    },
                ) {
                    Text(
                        text = if (isChinese) "去连接模型" else "Connect",
                        style = MaterialTheme.typography.labelSmall,
                    )
                }
            }
        }
    }
}

data class SmartFormBarSummary(
    val filledCount: Int,
    val estimatedCount: Int,
    val isOfflineFallback: Boolean,
) {
    fun message(isChinese: Boolean): String = if (isChinese) {
        when {
            isOfflineFallback -> "已离线填入 $filledCount 项，请核对后保存"
            estimatedCount > 0 -> "已填好 $filledCount 项，其中 $estimatedCount 项为估算，请核对后保存"
            else -> "已填好 $filledCount 项，请核对后保存"
        }
    } else {
        when {
            isOfflineFallback -> "Filled $filledCount field(s) offline — review before saving"
            estimatedCount > 0 -> "Filled $filledCount field(s) ($estimatedCount estimated) — review before saving"
            else -> "Filled $filledCount field(s) — review before saving"
        }
    }
}
