package app.holm.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.FolderOpen
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material.icons.outlined.UploadFile
import androidx.compose.material.icons.outlined.WarningAmber
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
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
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import java.util.Locale
import kotlinx.coroutines.launch

enum class DropDataFormatOption {
    AUTO,
    CSV,
    TSV,
    JSON_ARRAY,
    MARKDOWN_FOLDER,
}

data class DropInferredFieldUi(
    val fieldName: String,
    val displayLabel: String,
    val fieldTypeLabel: String,
    val sampleValues: List<String>,
)

data class DropPreviewRowUi(
    val rowIndex: Int,
    val displayCells: Map<String, String>,
)

data class DropDataPreviewUi(
    val detectedFormat: DropDataFormatOption,
    val suggestedName: String,
    val suggestedTheme: String,
    val suggestedPrimitive: String,
    val rowCount: Int,
    val columnHeaders: List<String>,
    val fields: List<DropInferredFieldUi>,
    val previewRows: List<DropPreviewRowUi>,
    val warnings: List<String>,
)

sealed interface DropDataSourcePayload {
    data class Bytes(
        val data: ByteArray,
        val format: DropDataFormatOption,
        val titleHint: String? = null,
    ) : DropDataSourcePayload

    data class MarkdownFolder(val path: String) : DropDataSourcePayload
}

data class DropDataCommitResultUi(
    val islandId: String,
    val islandName: String,
    val insertedCount: Int,
    val warnings: List<String>,
)

data class DataToIslandSheetCallbacks(
    val preview: suspend (
        input: DropDataSourcePayload,
        themeOverride: String?,
        primitiveOverride: String?,
        islandNameOverride: String?,
    ) -> DropDataPreviewUi,
    val commit: suspend (
        input: DropDataSourcePayload,
        themeOverride: String?,
        primitiveOverride: String?,
        islandNameOverride: String?,
    ) -> DropDataCommitResultUi,
)

private data class DropChoiceOption(
    val id: String,
    val labelZh: String,
    val labelEn: String,
)

private val kThemeOptions = listOf(
    DropChoiceOption("native", "原生极简", "Native"),
    DropChoiceOption("swiss_brutal", "波普野兽派", "Swiss Brutal"),
    DropChoiceOption("editorial_paper", "纸墨志", "Editorial Paper"),
    DropChoiceOption("cyber_telemetry", "暗夜遥测", "Cyber Telemetry"),
    DropChoiceOption("bento_glass", "柔光玻璃", "Bento Glass"),
    DropChoiceOption("eink_mono", "墨水屏", "E-Ink Mono"),
    DropChoiceOption("washi_journal", "和纸手账", "Washi Journal"),
    DropChoiceOption("retro_arcade", "复古掌机", "Retro Arcade"),
    DropChoiceOption("film_studio", "胶片暗房", "Film Studio"),
    DropChoiceOption("botanical_zen", "森系茶室", "Botanical Zen"),
    DropChoiceOption("blueprint_arch", "建筑蓝图", "Blueprint"),
    DropChoiceOption("warm_clay", "温润陶瓷", "Warm Clay"),
)

private val kPrimitiveOptions = listOf(
    DropChoiceOption("kanban_board", "看板", "Board"),
    DropChoiceOption("timeline", "时间线", "Timeline"),
    DropChoiceOption("heatmap_grid", "活跃热力图", "Heatmap"),
    DropChoiceOption("cover_shelf", "封面书架", "Shelf"),
    DropChoiceOption("chart", "图表总览", "Chart"),
    DropChoiceOption("metric_grid", "指标卡片", "Metrics"),
    DropChoiceOption("list", "清晰列表", "List"),
)

/**
 * Android Jetpack Compose sheet for "drop real data -> 10s island" matching Apple parity:
 * - Zero API key, 100% local deterministic preview (first 20 rows, original human headers).
 * - Instant switching across all 12 curated themes and primary view layouts.
 * - Strict dp layout offsets throughout.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DataToIslandSheet(
    callbacks: DataToIslandSheetCallbacks,
    initialSource: DropDataSourcePayload? = null,
    sourceRevision: Long = 0L,
    onPickFile: () -> Unit,
    onPickFolder: () -> Unit,
    onCreated: (DropDataCommitResultUi) -> Unit,
    onDismiss: () -> Unit,
) {
    val isEnglish = remember { Locale.getDefault().language.startsWith("en") }
    val scope = rememberCoroutineScope()

    // Key the whole per-source session on the delivery revision: a new SAF
    // selection recreates the state synchronously, so preview/name/theme/
    // primitive/error/busy can never survive a source change (Item112 P1).
    var session by remember(sourceRevision) {
        mutableStateOf(DropImportSession.initial(initialSource, sourceRevision))
    }
    var themeMenuOpen by remember { mutableStateOf(false) }
    var primitiveMenuOpen by remember { mutableStateOf(false) }

    fun runPreview(base: DropImportSessionState, useOverrides: Boolean) {
        val input = base.source ?: return
        session = DropImportSession.previewStarted(base)
        val themeArg = if (useOverrides) base.themeId else null
        val primArg = if (useOverrides) base.primitiveId else null
        val nameArg = if (useOverrides && base.nameDraft.isNotBlank()) base.nameDraft.trim() else null
        scope.launch {
            try {
                val res = callbacks.preview(input, themeArg, primArg, nameArg)
                session = DropImportSession.previewSucceeded(
                    session,
                    res,
                    applySuggestions = !useOverrides,
                )
            } catch (e: Throwable) {
                session = DropImportSession.previewFailed(
                    session,
                    e.message ?: if (isEnglish) "Failed to preview file" else "预览失败，请检查文件格式",
                )
            }
        }
    }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = if (isEnglish) "Data to Island" else "数据一键成岛",
                    style = MaterialTheme.typography.titleLarge,
                    fontWeight = FontWeight.SemiBold,
                )
                TextButton(onClick = onDismiss) {
                    Text(if (isEnglish) "Cancel" else "取消")
                }
            }

            // Source picker card
            Surface(
                shape = RoundedCornerShape(14.dp),
                tonalElevation = 1.dp,
                modifier = Modifier
                    .fillMaxWidth()
                    .border(
                        width = 1.dp,
                        color = MaterialTheme.colorScheme.outlineVariant,
                        shape = RoundedCornerShape(14.dp),
                    ),
            ) {
                Column(
                    modifier = Modifier.padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text(
                        text = if (isEnglish) {
                            "Choose CSV, TSV, JSON, or a Markdown notes folder"
                        } else {
                            "选择 CSV、TSV、JSON 文件或 Markdown 笔记文件夹"
                        },
                        style = MaterialTheme.typography.bodyMedium,
                        fontWeight = FontWeight.Medium,
                    )
                    Text(
                        text = if (isEnglish) {
                            "Analyzed locally with no API key. Preview before saving."
                        } else {
                            "全程本机解析，无需密钥；确认预览后再创建小岛。"
                        },
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(onClick = onPickFile, enabled = !session.busy) {
                            Icon(Icons.Outlined.UploadFile, contentDescription = null)
                            Spacer(Modifier.width(6.dp))
                            Text(if (isEnglish) "Data File" else "选择数据文件")
                        }
                        OutlinedButton(onClick = onPickFolder, enabled = !session.busy) {
                            Icon(Icons.Outlined.FolderOpen, contentDescription = null)
                            Spacer(Modifier.width(6.dp))
                            Text(if (isEnglish) "Notes Folder" else "笔记文件夹")
                        }
                    }
                    // Shown whenever the current source lacks a preview for
                    // itself. A stale preview from a previous source can never
                    // hide this button because selecting a source resets it.
                    if (session.needsPreview) {
                        TextButton(
                            onClick = { runPreview(session, false) },
                            enabled = !session.busy,
                        ) {
                            Text(if (isEnglish) "Generate Preview" else "生成实时预览")
                        }
                    }
                }
            }

            session.errorMessage?.let { msg ->
                DropBannerCard(text = msg, isError = true)
            }

            // Only render a preview that belongs to the current source revision.
            session.preview?.takeIf { session.previewCurrent }?.let { data ->
                OutlinedTextField(
                    value = session.nameDraft,
                    onValueChange = { session = DropImportSession.nameChanged(session, it) },
                    label = { Text(if (isEnglish) "Island Name" else "小岛名称") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Box(modifier = Modifier.weight(1f)) {
                        val activeTheme = kThemeOptions.find { it.id == session.themeId }
                        OutlinedButton(
                            onClick = { themeMenuOpen = true },
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Text(
                                text = activeTheme?.let { if (isEnglish) it.labelEn else it.labelZh }
                                    ?: session.themeId,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        DropdownMenu(
                            expanded = themeMenuOpen,
                            onDismissRequest = { themeMenuOpen = false },
                        ) {
                            kThemeOptions.forEach { option ->
                                DropdownMenuItem(
                                    text = { Text(if (isEnglish) option.labelEn else option.labelZh) },
                                    onClick = {
                                        val updated = DropImportSession.themeSelected(session, option.id)
                                        session = updated
                                        themeMenuOpen = false
                                        runPreview(updated, true)
                                    },
                                )
                            }
                        }
                    }

                    Box(modifier = Modifier.weight(1f)) {
                        val activePrim = kPrimitiveOptions.find { it.id == session.primitiveId }
                        OutlinedButton(
                            onClick = { primitiveMenuOpen = true },
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Text(
                                text = activePrim?.let { if (isEnglish) it.labelEn else it.labelZh }
                                    ?: session.primitiveId,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        DropdownMenu(
                            expanded = primitiveMenuOpen,
                            onDismissRequest = { primitiveMenuOpen = false },
                        ) {
                            kPrimitiveOptions.forEach { option ->
                                DropdownMenuItem(
                                    text = { Text(if (isEnglish) option.labelEn else option.labelZh) },
                                    onClick = {
                                        val updated = DropImportSession.primitiveSelected(session, option.id)
                                        session = updated
                                        primitiveMenuOpen = false
                                        runPreview(updated, true)
                                    },
                                )
                            }
                        }
                    }
                }

                data.warnings.forEach { warning ->
                    DropBannerCard(text = warning, isError = false)
                }

                Text(
                    text = if (isEnglish) "Detected Columns" else "识别到的列",
                    style = MaterialTheme.typography.titleSmall,
                )
                LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    items(data.fields, key = { it.fieldName }) { field ->
                        FilterChip(
                            selected = false,
                            onClick = {},
                            label = {
                                Text("${field.displayLabel} · ${localizeDropFieldType(field.fieldTypeLabel, isEnglish)}")
                            },
                        )
                    }
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        text = if (isEnglish) "Live Preview" else "实时数据预览",
                        style = MaterialTheme.typography.titleSmall,
                    )
                    Text(
                        text = if (isEnglish) {
                            "First ${data.previewRows.size} / ${data.rowCount} rows"
                        } else {
                            "前 ${data.previewRows.size} 行 / 共 ${data.rowCount} 行"
                        },
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }

                val hScroll = rememberScrollState()
                Surface(
                    shape = RoundedCornerShape(10.dp),
                    modifier = Modifier
                        .fillMaxWidth()
                        .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(10.dp)),
                ) {
                    Column(modifier = Modifier.horizontalScroll(hScroll)) {
                        // Header row showing exact original human-readable column headers
                        Row(
                            modifier = Modifier
                                .background(MaterialTheme.colorScheme.surfaceVariant)
                                .padding(vertical = 8.dp, horizontal = 8.dp),
                        ) {
                            Text(
                                text = "#",
                                style = MaterialTheme.typography.labelMedium,
                                fontWeight = FontWeight.SemiBold,
                                modifier = Modifier.width(36.dp),
                            )
                            data.columnHeaders.forEach { header ->
                                Text(
                                    text = header,
                                    style = MaterialTheme.typography.labelMedium,
                                    fontWeight = FontWeight.SemiBold,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.width(120.dp).padding(end = 8.dp),
                                )
                            }
                        }
                        data.previewRows.forEach { row ->
                            HorizontalDivider()
                            Row(modifier = Modifier.padding(vertical = 6.dp, horizontal = 8.dp)) {
                                Text(
                                    text = row.rowIndex.toString(),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    modifier = Modifier.width(36.dp),
                                )
                                data.columnHeaders.forEach { header ->
                                    Text(
                                        text = row.displayCells[header].orEmpty(),
                                        style = MaterialTheme.typography.bodySmall,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                        modifier = Modifier.width(120.dp).padding(end = 8.dp),
                                    )
                                }
                            }
                        }
                    }
                }

                Button(
                    onClick = {
                        val current = session
                        val src = current.source ?: return@Button
                        // Defense in depth: never commit unless the rendered
                        // preview was generated for this exact source revision.
                        if (!current.previewCurrent) return@Button
                        session = DropImportSession.commitStarted(current)
                        scope.launch {
                            try {
                                val outcome = callbacks.commit(
                                    src,
                                    current.themeId,
                                    current.primitiveId,
                                    current.commitNameOverride,
                                )
                                onCreated(outcome)
                            } catch (e: Throwable) {
                                session = DropImportSession.commitFailed(
                                    session,
                                    e.message
                                        ?: if (isEnglish) "Failed to create island" else "创建小岛失败",
                                )
                            }
                        }
                    },
                    enabled = session.canCommit,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(if (isEnglish) "Create Island" else "创建小岛")
                }
            }

            Spacer(Modifier.height(16.dp))
        }
    }
}

private fun localizeDropFieldType(raw: String, isEnglish: Boolean): String =
    when (raw.trim().lowercase(Locale.ROOT)) {
        "timestamp", "date", "datetime" -> if (isEnglish) "Date" else "日期"
        "enum" -> if (isEnglish) "Category" else "分类"
        "text", "string" -> if (isEnglish) "Text" else "文本"
        "number", "float", "int", "integer" -> if (isEnglish) "Number" else "数字"
        "bool", "boolean" -> if (isEnglish) "Toggle" else "开关"
        else -> raw
    }

@Composable
private fun DropBannerCard(text: String, isError: Boolean) {
    val bg = if (isError) {
        MaterialTheme.colorScheme.errorContainer
    } else {
        MaterialTheme.colorScheme.secondaryContainer
    }
    val fg = if (isError) {
        MaterialTheme.colorScheme.onErrorContainer
    } else {
        MaterialTheme.colorScheme.onSecondaryContainer
    }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .background(bg, RoundedCornerShape(8.dp))
            .padding(10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(
            imageVector = if (isError) Icons.Outlined.WarningAmber else Icons.Outlined.Info,
            contentDescription = null,
            tint = fg,
        )
        Text(text = text, style = MaterialTheme.typography.bodySmall, color = fg)
    }
}
