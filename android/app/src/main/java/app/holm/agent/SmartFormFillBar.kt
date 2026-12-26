package app.holm.agent

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Undo
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.FolderOpen
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.PhotoCamera
import androidx.compose.material.icons.rounded.PhotoLibrary
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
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
import java.io.ByteArrayOutputStream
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
 * Strictly single-row noise-free AI & receipt/photo bar mounted atop `CompactForm`
 * (Item 99 A10.8, parity with Apple `SmartFormFillBar`):
 * - Strictly single top row: `[ ✨ 一句话描述，或拍小票自动填表… ] [ 📷 ] [ 填表 ]` (soft green tint)
 * - `✨ 补全剩余空项` is NO LONGER a second top row; it now lives dynamically in the form's bottom-left action bar.
 * - Optional post-fill summary strip with one-tap `撤销填充` + quiet offline connect hint.
 */
@Composable
fun SmartFormFillBar(
    entity: String,
    hasManualValue: Boolean = false,
    hasEmptyField: Boolean = false,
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

    val isDarkSurface = theme.bgCard.luminance() < 0.45f
    val softGreenBg = if (isDarkSurface) Color(0xFF22C55E).copy(alpha = 0.12f) else Color(0xFFF4FBF6)
    val softGreenBorder = if (isDarkSurface) Color(0xFF22C55E).copy(alpha = 0.34f) else Color(0xFFCDE8D5)
    val greenCta = if (isDarkSurface) Color(0xFF4ADE80) else Color(0xFF16A34A)

    var inputText by remember(entity) { mutableStateOf("") }
    var isFilling by remember(entity) { mutableStateOf(false) }
    var showConnectHint by remember(entity) { mutableStateOf(false) }
    var photoMenuExpanded by remember(entity) { mutableStateOf(false) }

    fun triggerFill(mode: FfiSmartFormMode, text: String, image: AgentPendingImage?) {
        if (isFilling) return
        if (!provider.isModelConfigured && mode == FfiSmartFormMode.FROM_IMAGE) {
            // Still retain attached image so the user can save it with the record even offline.
            if (image != null) {
                onResult(
                    SmartFormFillOutcome(
                        fields = emptyMap(),
                        sources = emptyMap(),
                        estimationNotes = emptyMap(),
                        quickAdjustments = emptyList(),
                        diagnostics = emptyList(),
                        isOfflineFallback = true,
                    ),
                    image,
                )
            }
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
                if (mode == FfiSmartFormMode.FROM_TEXT && outcome.fields.isNotEmpty()) {
                    inputText = ""
                }
            }
        }
    }

    fun handlePickedUri(uri: Uri?) {
        if (uri == null) return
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

    val photoPicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.PickVisualMedia(),
        onResult = ::handlePickedUri,
    )

    val filePicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.GetContent(),
        onResult = ::handlePickedUri,
    )

    val cameraLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.TakePicturePreview(),
    ) { bitmap: Bitmap? ->
        if (bitmap == null) return@rememberLauncherForActivityResult
        isFilling = true
        scope.launch {
            val img = withContext(Dispatchers.IO) {
                runCatching {
                    val out = ByteArrayOutputStream()
                    bitmap.compress(Bitmap.CompressFormat.JPEG, 90, out)
                    AgentImageResizer.prepareBytes(out.toByteArray())
                }.getOrNull()
            }
            isFilling = false
            if (img != null) {
                triggerFill(FfiSmartFormMode.FROM_IMAGE, inputText, img)
            }
        }
    }

    Column(
        modifier = modifier
            .fillMaxWidth()
            .testTag("smart_form_fill_bar"),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Surface(
            modifier = Modifier
                .fillMaxWidth()
                .testTag("smart_form_single_row"),
            shape = RoundedCornerShape(12.dp),
            color = softGreenBg,
            border = BorderStroke(1.dp, softGreenBorder),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 10.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.AutoAwesome,
                    contentDescription = null,
                    tint = greenCta,
                    modifier = Modifier.size(16.dp),
                )

                Box(
                    modifier = Modifier
                        .weight(1f)
                        .padding(vertical = 4.dp),
                    contentAlignment = Alignment.CenterStart,
                ) {
                    if (inputText.isEmpty()) {
                        Text(
                            text = if (isChinese) "一句话描述，或拍小票自动填表…" else "Describe in one line, or snap a receipt…",
                            style = MaterialTheme.typography.bodySmall,
                            color = theme.textSecondary,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    BasicTextField(
                        value = inputText,
                        onValueChange = { inputText = it },
                        modifier = Modifier
                            .fillMaxWidth()
                            .testTag("smart_form_input"),
                        singleLine = true,
                        textStyle = MaterialTheme.typography.bodySmall.copy(color = theme.textPrimary),
                        cursorBrush = SolidColor(greenCta),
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

                Box {
                    IconButton(
                        onClick = { photoMenuExpanded = true },
                        enabled = !isFilling,
                        modifier = Modifier
                            .size(32.dp)
                            .testTag("smart_form_photo_button"),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.PhotoCamera,
                            contentDescription = if (isChinese) "拍小票或选图填表" else "Snap receipt or choose photo",
                            tint = greenCta,
                            modifier = Modifier.size(17.dp),
                        )
                    }
                    DropdownMenu(
                        expanded = photoMenuExpanded,
                        onDismissRequest = { photoMenuExpanded = false },
                    ) {
                        DropdownMenuItem(
                            text = { Text(if (isChinese) "拍照识图" else "Take photo") },
                            leadingIcon = { Icon(Icons.Rounded.PhotoCamera, contentDescription = null) },
                            onClick = {
                                photoMenuExpanded = false
                                cameraLauncher.launch(null)
                            },
                        )
                        DropdownMenuItem(
                            text = { Text(if (isChinese) "从相册选图" else "Choose from library") },
                            leadingIcon = { Icon(Icons.Rounded.PhotoLibrary, contentDescription = null) },
                            onClick = {
                                photoMenuExpanded = false
                                photoPicker.launch(
                                    PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly),
                                )
                            },
                        )
                        DropdownMenuItem(
                            text = { Text(if (isChinese) "选择图片文件" else "Choose image file") },
                            leadingIcon = { Icon(Icons.Rounded.FolderOpen, contentDescription = null) },
                            onClick = {
                                photoMenuExpanded = false
                                filePicker.launch("image/*")
                            },
                        )
                    }
                }

                if (isFilling) {
                    CircularProgressIndicator(
                        modifier = Modifier
                            .padding(horizontal = 8.dp)
                            .size(16.dp),
                        strokeWidth = 2.dp,
                        color = greenCta,
                    )
                } else {
                    Text(
                        text = if (isChinese) "填表" else "Fill",
                        style = MaterialTheme.typography.labelMedium.copy(fontWeight = FontWeight.SemiBold),
                        color = if (inputText.isNotBlank()) greenCta else theme.textSecondary,
                        modifier = Modifier
                            .clip(RoundedCornerShape(8.dp))
                            .clickable(enabled = inputText.isNotBlank()) {
                                triggerFill(FfiSmartFormMode.FROM_TEXT, inputText, null)
                            }
                            .padding(horizontal = 8.dp, vertical = 5.dp)
                            .testTag("smart_form_fill_cta"),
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
                        .padding(horizontal = 6.dp, vertical = 2.dp)
                        .testTag("smart_form_undo"),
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

/**
 * Thumbnail preview & removal strip for a pending image attached to a form (Item 99 A10.5,
 * parity with Apple `SmartFormAttachmentStrip`).
 */
@Composable
fun SmartFormAttachmentStrip(
    image: AgentPendingImage,
    isChinese: Boolean,
    onClear: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    val previewBitmap = remember(image) {
        runCatching {
            val bytes = if (image.thumbJpegBytes.isNotEmpty()) image.thumbJpegBytes else image.mainJpegBytes
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
        }.getOrNull()
    }
    Surface(
        modifier = modifier
            .fillMaxWidth()
            .testTag("smart_form_attachment_strip"),
        shape = RoundedCornerShape(10.dp),
        color = theme.bgSurface.copy(alpha = 0.7f),
        border = BorderStroke(1.dp, theme.border),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 10.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(42.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .background(theme.border.copy(alpha = 0.35f)),
                contentAlignment = Alignment.Center,
            ) {
                if (previewBitmap != null) {
                    Image(
                        bitmap = previewBitmap,
                        contentDescription = null,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.size(42.dp),
                    )
                } else {
                    Icon(
                        imageVector = Icons.Rounded.Image,
                        contentDescription = null,
                        tint = theme.textSecondary,
                        modifier = Modifier.size(20.dp),
                    )
                }
            }
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Text(
                    text = if (isChinese) "已附图片（保存记录时自动归档）" else "Attached photo (saved with entry)",
                    style = MaterialTheme.typography.bodySmall.copy(fontWeight = FontWeight.Medium),
                    color = theme.textPrimary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = "${image.width} × ${image.height} px",
                    style = MaterialTheme.typography.labelSmall,
                    color = theme.textSecondary,
                )
            }
            IconButton(
                onClick = onClear,
                modifier = Modifier
                    .size(32.dp)
                    .testTag("smart_form_attachment_clear"),
            ) {
                Icon(
                    imageVector = Icons.Rounded.Close,
                    contentDescription = if (isChinese) "移除图片" else "Remove photo",
                    tint = theme.textSecondary,
                    modifier = Modifier.size(18.dp),
                )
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
