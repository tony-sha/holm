package app.holm.media

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AddPhotoAlternate
import androidx.compose.material.icons.outlined.FolderOpen
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Pure local image picker using Android Photo Picker (`PickVisualMedia`) with SAF (`OpenDocument`)
 * fallback. Zero Google Play Services dependencies and zero cloud uploads.
 */
@Composable
fun HolmLocalMediaPickerButton(
    label: String = "添加照片",
    onPrepared: (PreparedLocalMedia) -> Unit,
    onError: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var isProcessing by remember { mutableStateOf(false) }

    fun handleUri(uri: android.net.Uri?) {
        if (uri == null) return
        scope.launch {
            isProcessing = true
            val result = withContext(Dispatchers.IO) {
                LocalMediaProcessor.readAndPrepare(context, uri)
            }
            isProcessing = false
            result
                .onSuccess(onPrepared)
                .onFailure { onError(it.message ?: "读取图片失败，请重试。") }
        }
    }

    val photoPickerLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.PickVisualMedia(),
        onResult = ::handleUri,
    )
    val safLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument(),
        onResult = ::handleUri,
    )

    Row(
        modifier = modifier,
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Button(
            onClick = {
                photoPickerLauncher.launch(
                    PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly),
                )
            },
            enabled = !isProcessing,
        ) {
            Icon(imageVector = Icons.Outlined.AddPhotoAlternate, contentDescription = null)
            Text(text = if (isProcessing) "处理中…" else label)
        }
        IconButton(
            onClick = {
                safLauncher.launch(arrayOf("image/jpeg", "image/png", "image/webp"))
            },
            enabled = !isProcessing,
        ) {
            Icon(imageVector = Icons.Outlined.FolderOpen, contentDescription = "从文件夹选择图片")
        }
    }
}
