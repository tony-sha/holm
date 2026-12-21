package app.holm.theme

import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.holm.ui.HolmReducedMotion
import app.holm.ui.rememberHolmReducedMotion
import uniffi.holm_ffi.FfiStoredThemePack
import uniffi.holm_ffi.FfiThemePackValidationResult
import java.util.Locale

data class ThemePackModeColors(
    val bgSurface: String,
    val bgCard: String,
    val textPrimary: String,
    val textSecondary: String,
    val accent: String,
    val accentFg: String,
)

data class ThemePackPreviewColors(
    val light: ThemePackModeColors,
    val dark: ThemePackModeColors,
)

object ThemePackLocalHelper {
    private val HEX_REGEX = Regex("^#[0-9a-fA-F]{6}$")

    fun parseHexArgb(raw: String): Long? {
        if (!HEX_REGEX.matches(raw)) return null
        val rgb = raw.substring(1).toLong(16)
        return 0xFF000000L or rgb
    }

    fun parsePreviewColors(rawJson: String): ThemePackPreviewColors? {
        fun extractModeBlock(modeKey: String): String? {
            val keyPattern = Regex(""""$modeKey"\s*:\s*\{([^}]*)\}""")
            return keyPattern.find(rawJson)?.groupValues?.getOrNull(1)
        }

        fun extractSlot(block: String, slot: String): String? {
            val slotPattern = Regex(""""$slot"\s*:\s*"([^"]*)"""")
            return slotPattern.find(block)?.groupValues?.getOrNull(1)
        }

        fun readMode(modeKey: String): ThemePackModeColors? {
            val block = extractModeBlock(modeKey) ?: return null
            return ThemePackModeColors(
                bgSurface = extractSlot(block, "bg_surface") ?: return null,
                bgCard = extractSlot(block, "bg_card") ?: return null,
                textPrimary = extractSlot(block, "text_primary") ?: return null,
                textSecondary = extractSlot(block, "text_secondary") ?: return null,
                accent = extractSlot(block, "accent") ?: return null,
                accentFg = extractSlot(block, "accent_fg") ?: return null,
            )
        }

        val light = readMode("light") ?: return null
        val dark = readMode("dark") ?: return null
        return ThemePackPreviewColors(light = light, dark = dark)
    }

    fun localContrastWarnings(rawJson: String, isChinese: Boolean): List<String> {
        val parsed = parsePreviewColors(rawJson) ?: return emptyList()
        val warnings = mutableListOf<String>()
        val modes = listOf(
            (if (isChinese) "浅色" else "Light") to parsed.light,
            (if (isChinese) "深色" else "Dark") to parsed.dark,
        )
        for ((modeLabel, mode) in modes) {
            val checks = listOf(
                Triple(if (isChinese) "主文字与卡片" else "Primary text / card", mode.textPrimary, mode.bgCard),
                Triple(if (isChinese) "主文字与背景" else "Primary text / surface", mode.textPrimary, mode.bgSurface),
                Triple(if (isChinese) "次文字与卡片" else "Secondary text / card", mode.textSecondary, mode.bgCard),
                Triple(if (isChinese) "强调按钮文字" else "Accent label / accent", mode.accentFg, mode.accent),
            )
            for ((pairLabel, fgHex, bgHex) in checks) {
                val fg = parseHexArgb(fgHex) ?: continue
                val bg = parseHexArgb(bgHex) ?: continue
                val ratio = ContrastUtils.contrastRatio(fg, bg)
                if (ratio < 4.5) {
                    val ratioStr = String.format(Locale.US, "%.2f:1", ratio)
                    warnings.add(
                        if (isChinese) {
                            "${modeLabel}模式 · $pairLabel 对比度仅 $ratioStr（需 ≥ 4.5:1）"
                        } else {
                            "$modeLabel · $pairLabel contrast is $ratioStr (minimum 4.5:1)"
                        }
                    )
                }
            }
        }
        return warnings
    }

    fun humanizeError(raw: String, isChinese: Boolean): String {
        val lower = raw.lowercase(Locale.ROOT)
        return when {
            lower.contains("unknown field") || lower.contains("invalid theme pack json") ->
                if (isChinese) {
                    "包含不支持的字段或格式错误，主题包仅允许标准色值字段。"
                } else {
                    "Contains unsupported fields or invalid format. Only standard color slots are allowed."
                }
            lower.contains("invalid hex color") ->
                if (isChinese) {
                    "所有颜色必须使用 #RRGGBB 格式，已拦截外部链接或样式注入。"
                } else {
                    "Every color must use strict #RRGGBB format. Links and styles are blocked."
                }
            lower.contains("too large") || lower.contains("maximum size") ->
                if (isChinese) {
                    "主题包体积超出上限（最多 16 KB）。"
                } else {
                    "Theme pack file is too large (maximum 16 KB)."
                }
            lower.contains("contrast ratio") ->
                if (isChinese) {
                    "对比度未达标（需 ≥ 4.5:1）：$raw"
                } else {
                    "Contrast check failed: $raw"
                }
            else -> raw
        }
    }
}

/**
 * Local community theme pack library sheet (import / export / apply / delete).
 *
 * Parity with Apple `ThemePackViews.swift`:
 * - Strictly `dp` values (INV-11)
 * - Zero technical jargon (INV-5)
 * - Respects `rememberHolmReducedMotion()` (INV-11)
 * - Displays measured WCAG AA contrast errors clearly (TC-V050-39..40)
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ThemePackSheet(
    packs: List<FfiStoredThemePack>,
    isChinese: Boolean,
    onValidatePack: (rawJson: String) -> FfiThemePackValidationResult,
    onImportPack: (rawJson: String, nowMs: Long) -> Result<FfiStoredThemePack>,
    onDeletePack: (packId: String) -> Unit,
    onApplyPack: (packId: String) -> Unit,
    onClearAppliedPack: (() -> Unit)? = null,
    onDismiss: () -> Unit,
) {
    val reduceMotion = rememberHolmReducedMotion()
    val fadeMs = HolmReducedMotion.durationMillis(140, reduceMotion)
    val clipboard = LocalClipboardManager.current

    var showImportDialog by remember { mutableStateOf(false) }
    var importDraft by remember { mutableStateOf("") }
    var validationErrors by remember { mutableStateOf<List<String>>(emptyList()) }
    var statusMessage by remember { mutableStateOf<String?>(null) }
    var pendingDelete by remember { mutableStateOf<FfiStoredThemePack?>(null) }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = if (isChinese) "主题包" else "Theme Packs",
                    style = MaterialTheme.typography.titleLarge,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(
                        onClick = {
                            importDraft = ""
                            validationErrors = emptyList()
                            showImportDialog = true
                        },
                    ) {
                        Text(if (isChinese) "导入" else "Import")
                    }
                    TextButton(onClick = onDismiss) {
                        Text(if (isChinese) "完成" else "Done")
                    }
                }
            }

            Text(
                text = if (isChinese) {
                    "主题包仅保存在本机，不支持脚本或外部链接，浅深双模式对比度均需 ≥ 4.5:1。"
                } else {
                    "Stored strictly on this device. No scripts or external links; both modes require ≥ 4.5:1 contrast."
                },
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )

            androidx.compose.animation.AnimatedVisibility(
                visible = !statusMessage.isNullOrBlank(),
                enter = androidx.compose.animation.fadeIn(
                    animationSpec = androidx.compose.animation.core.tween(fadeMs)
                ),
                exit = androidx.compose.animation.fadeOut(
                    animationSpec = androidx.compose.animation.core.tween(fadeMs)
                ),
            ) {
                Surface(
                    shape = RoundedCornerShape(10.dp),
                    color = MaterialTheme.colorScheme.primaryContainer,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(
                        text = statusMessage ?: "",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onPrimaryContainer,
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                    )
                }
            }

            if (packs.isEmpty()) {
                Text(
                    text = if (isChinese) {
                        "还没有导入主题包，点击「导入」粘贴安全配色文件即可使用。"
                    } else {
                        "No theme packs yet. Tap Import to add a safe JSON palette."
                    },
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(vertical = 20.dp),
                )
            } else {
                packs.forEach { pack ->
                    val displayName = if (isChinese) pack.name else pack.nameEn
                    val previewColors = remember(pack.packJson) {
                        ThemePackLocalHelper.parsePreviewColors(pack.packJson)
                    }
                    Surface(
                        modifier = Modifier.fillMaxWidth(),
                        shape = RoundedCornerShape(14.dp),
                        tonalElevation = 2.dp,
                    ) {
                        Column(
                            modifier = Modifier.padding(14.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                if (previewColors != null) {
                                    DualModeThemeSwatch(previewColors)
                                }
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(
                                        text = displayName,
                                        style = MaterialTheme.typography.titleMedium,
                                        fontWeight = FontWeight.SemiBold,
                                    )
                                    Text(
                                        text = if (isChinese) "作者：${pack.author}" else "By ${pack.author}",
                                        style = MaterialTheme.typography.labelSmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                            }

                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                Button(
                                    onClick = {
                                        onApplyPack(pack.packId)
                                        statusMessage = if (isChinese) {
                                            "已应用主题包「$displayName」"
                                        } else {
                                            "Applied \"$displayName\""
                                        }
                                    },
                                ) {
                                    Text(if (isChinese) "应用" else "Apply")
                                }
                                OutlinedButton(
                                    onClick = {
                                        clipboard.setText(AnnotatedString(pack.packJson))
                                        statusMessage = if (isChinese) "已复制主题包内容" else "Copied theme pack"
                                    },
                                ) {
                                    Text(if (isChinese) "导出" else "Export")
                                }
                                Spacer(modifier = Modifier.weight(1f))
                                IconButton(onClick = { pendingDelete = pack }) {
                                    Icon(
                                        imageVector = Icons.Default.Delete,
                                        contentDescription = if (isChinese) "删除$displayName" else "Delete $displayName",
                                        tint = MaterialTheme.colorScheme.error,
                                    )
                                }
                            }
                        }
                    }
                }
            }

            if (onClearAppliedPack != null) {
                OutlinedButton(
                    onClick = {
                        onClearAppliedPack()
                        statusMessage = if (isChinese) "已恢复内置主题配色" else "Restored built-in colors"
                    },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(if (isChinese) "恢复内置主题配色" else "Restore built-in colors")
                }
            }
        }
    }

    if (showImportDialog) {
        AlertDialog(
            onDismissRequest = { showImportDialog = false },
            title = { Text(if (isChinese) "导入主题包" else "Import theme pack") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    OutlinedTextField(
                        value = importDraft,
                        onValueChange = {
                            importDraft = it
                            validationErrors = emptyList()
                        },
                        label = { Text(if (isChinese) "粘贴主题包内容" else "Paste theme pack JSON") },
                        textStyle = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
                        minLines = 6,
                        maxLines = 10,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    if (validationErrors.isNotEmpty()) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(10.dp))
                                .background(MaterialTheme.colorScheme.errorContainer)
                                .padding(10.dp),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Icon(
                                    imageVector = Icons.Default.Warning,
                                    contentDescription = null,
                                    tint = MaterialTheme.colorScheme.error,
                                    modifier = Modifier.size(16.dp),
                                )
                                Text(
                                    text = if (isChinese) "未通过安全或对比度校验" else "Validation failed",
                                    style = MaterialTheme.typography.labelMedium,
                                    fontWeight = FontWeight.SemiBold,
                                    color = MaterialTheme.colorScheme.onErrorContainer,
                                )
                            }
                            validationErrors.forEach { msg ->
                                Text(
                                    text = "• $msg",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onErrorContainer,
                                )
                            }
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(
                    enabled = importDraft.trim().isNotEmpty(),
                    onClick = {
                        val raw = importDraft.trim()
                        val check = onValidatePack(raw)
                        if (!check.valid) {
                            val localWarnings = ThemePackLocalHelper.localContrastWarnings(raw, isChinese)
                            validationErrors = if (localWarnings.isNotEmpty()) {
                                localWarnings
                            } else {
                                check.errorDetails.map { ThemePackLocalHelper.humanizeError(it, isChinese) }
                            }
                        } else {
                            val nowMs = System.currentTimeMillis()
                            onImportPack(raw, nowMs)
                                .onSuccess { saved ->
                                    val savedName = if (isChinese) saved.name else saved.nameEn
                                    statusMessage = if (isChinese) {
                                        "已导入主题包「$savedName」"
                                    } else {
                                        "Imported \"$savedName\""
                                    }
                                    showImportDialog = false
                                }
                                .onFailure { err ->
                                    validationErrors = listOf(
                                        ThemePackLocalHelper.humanizeError(err.message ?: "", isChinese)
                                    )
                                }
                        }
                    },
                ) {
                    Text(if (isChinese) "校验并导入" else "Validate & Import")
                }
            },
            dismissButton = {
                TextButton(onClick = { showImportDialog = false }) {
                    Text(if (isChinese) "取消" else "Cancel")
                }
            },
        )
    }

    val deleteTarget = pendingDelete
    if (deleteTarget != null) {
        val displayName = if (isChinese) deleteTarget.name else deleteTarget.nameEn
        AlertDialog(
            onDismissRequest = { pendingDelete = null },
            title = { Text(if (isChinese) "确认删除该主题包？" else "Delete this theme pack?") },
            text = {
                Text(
                    if (isChinese) {
                        "将从本机主题库移除「$displayName」。"
                    } else {
                        "\"$displayName\" will be removed from your local library."
                    }
                )
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        pendingDelete = null
                        onDeletePack(deleteTarget.packId)
                        statusMessage = if (isChinese) "已删除主题包" else "Deleted theme pack"
                    },
                ) {
                    Text(
                        text = if (isChinese) "删除" else "Delete",
                        color = MaterialTheme.colorScheme.error,
                    )
                }
            },
            dismissButton = {
                TextButton(onClick = { pendingDelete = null }) {
                    Text(if (isChinese) "取消" else "Cancel")
                }
            },
        )
    }
}

@Composable
private fun DualModeThemeSwatch(colors: ThemePackPreviewColors) {
    Row(
        modifier = Modifier
            .width(52.dp)
            .height(32.dp)
            .clip(RoundedCornerShape(8.dp))
            .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(8.dp)),
    ) {
        SwatchHalf(colors.light, Modifier.weight(1f))
        SwatchHalf(colors.dark, Modifier.weight(1f))
    }
}

@Composable
private fun SwatchHalf(mode: ThemePackModeColors, modifier: Modifier = Modifier) {
    val bg = ThemePackLocalHelper.parseHexArgb(mode.bgSurface)?.let { Color(it) }
        ?: MaterialTheme.colorScheme.surface
    val accent = ThemePackLocalHelper.parseHexArgb(mode.accent)?.let { Color(it) }
        ?: MaterialTheme.colorScheme.primary
    Box(
        modifier = modifier
            .height(32.dp)
            .background(bg),
    ) {
        Box(
            modifier = Modifier
                .align(Alignment.BottomEnd)
                .padding(4.dp)
                .size(10.dp)
                .clip(CircleShape)
                .background(accent),
        )
    }
}
