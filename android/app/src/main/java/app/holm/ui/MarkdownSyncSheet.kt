package app.holm.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.FolderOpen
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material.icons.outlined.Sync
import androidx.compose.material.icons.outlined.Upload
import androidx.compose.material.icons.outlined.WarningAmber
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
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

enum class MarkdownConflictChoiceUi {
    PREFER_FILE,
    PREFER_HOLM,
    SKIP,
}

data class MarkdownSyncReportUi(
    val exportedCount: Int,
    val importedCount: Int,
    val updatedCount: Int,
    val skippedCount: Int,
    val conflictPaths: List<String>,
    val warnings: List<String>,
)

data class MarkdownSyncSheetCallbacks(
    val exportFolder: suspend (folderPath: String) -> MarkdownSyncReportUi,
    val syncFolder: suspend (
        folderPath: String,
        policy: MarkdownConflictChoiceUi,
    ) -> MarkdownSyncReportUi,
)

/**
 * Android Jetpack Compose sheet for bidirectional Markdown / Obsidian folder sync
 * with explicit 3-way conflict resolution (Keep File / Keep Holm / Skip).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MarkdownSyncSheet(
    islandName: String,
    selectedFolderPath: String?,
    callbacks: MarkdownSyncSheetCallbacks,
    onPickFolder: () -> Unit,
    onSynced: (MarkdownSyncReportUi) -> Unit,
    onDismiss: () -> Unit,
) {
    val isEnglish = remember { Locale.getDefault().language.startsWith("en") }
    val scope = rememberCoroutineScope()

    var isBusy by remember { mutableStateOf(false) }
    var errorMessage by remember { mutableStateOf<String?>(null) }
    var latestReport by remember { mutableStateOf<MarkdownSyncReportUi?>(null) }
    var pendingConflicts by remember { mutableStateOf<List<String>>(emptyList()) }
    var showConflictDialog by remember { mutableStateOf(false) }

    fun runSync(policy: MarkdownConflictChoiceUi) {
        val path = selectedFolderPath ?: return
        isBusy = true
        errorMessage = null
        scope.launch {
            try {
                val report = callbacks.syncFolder(path, policy)
                latestReport = report
                if (policy == MarkdownConflictChoiceUi.SKIP && report.conflictPaths.isNotEmpty()) {
                    pendingConflicts = report.conflictPaths
                    showConflictDialog = true
                } else {
                    onSynced(report)
                }
            } catch (e: Throwable) {
                errorMessage = e.message ?: if (isEnglish) "Sync failed" else "同步失败"
            } finally {
                isBusy = false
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
                    text = if (isEnglish) "Markdown Sync · $islandName" else "Markdown 双向同步 · $islandName",
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                TextButton(onClick = onDismiss) {
                    Text(if (isEnglish) "Done" else "完成")
                }
            }

            Surface(
                shape = RoundedCornerShape(12.dp),
                modifier = Modifier
                    .fillMaxWidth()
                    .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(12.dp)),
            ) {
                Column(
                    modifier = Modifier.padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        text = if (isEnglish) "Target Vault / Notes Folder" else "目标笔记目录（兼容 Obsidian）",
                        style = MaterialTheme.typography.labelLarge,
                    )
                    Text(
                        text = selectedFolderPath
                            ?: if (isEnglish) "No folder selected yet" else "尚未选择本地文件夹",
                        style = MaterialTheme.typography.bodySmall,
                        color = if (selectedFolderPath == null) {
                            MaterialTheme.colorScheme.onSurfaceVariant
                        } else {
                            MaterialTheme.colorScheme.onSurface
                        },
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        OutlinedButton(onClick = onPickFolder, enabled = !isBusy) {
                            Icon(Icons.Outlined.FolderOpen, contentDescription = null)
                            Spacer(Modifier.width(6.dp))
                            Text(if (isEnglish) "Choose Folder" else "选择文件夹")
                        }
                        Text(
                            text = if (isEnglish) "Max 512 KiB/note" else "单篇上限 512 KiB",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }

            errorMessage?.let { msg ->
                SyncNoticeBanner(text = msg, isError = true)
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutlinedButton(
                    onClick = {
                        val path = selectedFolderPath ?: return@OutlinedButton
                        isBusy = true
                        errorMessage = null
                        scope.launch {
                            try {
                                val report = callbacks.exportFolder(path)
                                latestReport = report
                                onSynced(report)
                            } catch (e: Throwable) {
                                errorMessage = e.message ?: if (isEnglish) "Export failed" else "导出失败"
                            } finally {
                                isBusy = false
                            }
                        }
                    },
                    enabled = selectedFolderPath != null && !isBusy,
                    modifier = Modifier.weight(1f),
                ) {
                    Icon(Icons.Outlined.Upload, contentDescription = null)
                    Spacer(Modifier.width(6.dp))
                    Text(if (isEnglish) "Export Notes" else "导出为笔记")
                }

                Button(
                    onClick = { runSync(MarkdownConflictChoiceUi.SKIP) },
                    enabled = selectedFolderPath != null && !isBusy,
                    modifier = Modifier.weight(1f),
                ) {
                    Icon(Icons.Outlined.Sync, contentDescription = null)
                    Spacer(Modifier.width(6.dp))
                    Text(if (isEnglish) "Two-Way Sync" else "双向同步")
                }
            }

            latestReport?.let { report ->
                Surface(
                    shape = RoundedCornerShape(12.dp),
                    tonalElevation = 1.dp,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(
                        modifier = Modifier.padding(14.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            text = if (isEnglish) "Sync Result" else "同步结果",
                            style = MaterialTheme.typography.titleSmall,
                        )
                        Row(modifier = Modifier.fillMaxWidth()) {
                            SyncStatCell(if (isEnglish) "Exported" else "已导出", report.exportedCount, Modifier.weight(1f))
                            SyncStatCell(if (isEnglish) "Imported" else "已导入", report.importedCount, Modifier.weight(1f))
                            SyncStatCell(if (isEnglish) "Updated" else "已更新", report.updatedCount, Modifier.weight(1f))
                            SyncStatCell(if (isEnglish) "Skipped" else "已跳过", report.skippedCount, Modifier.weight(1f))
                        }
                        if (report.conflictPaths.isNotEmpty()) {
                            SyncNoticeBanner(
                                text = if (isEnglish) {
                                    "${report.conflictPaths.size} conflict(s) found. No content was overwritten."
                                } else {
                                    "检测到 ${report.conflictPaths.size} 个冲突文件，尚未覆盖任何内容。"
                                },
                                isError = false,
                            )
                            OutlinedButton(
                                onClick = {
                                    pendingConflicts = report.conflictPaths
                                    showConflictDialog = true
                                },
                            ) {
                                Text(if (isEnglish) "Resolve Conflicts" else "处理冲突")
                            }
                        }
                        report.warnings.forEach { warning ->
                            SyncNoticeBanner(text = warning, isError = false)
                        }
                    }
                }
            }

            Spacer(Modifier.height(16.dp))
        }
    }

    if (showConflictDialog) {
        val sample = pendingConflicts.take(3).joinToString("、")
        AlertDialog(
            onDismissRequest = { showConflictDialog = false },
            title = {
                Text(if (isEnglish) "Resolve Sync Conflicts" else "发现同步冲突，请选择处理方式")
            },
            text = {
                Text(
                    if (isEnglish) {
                        "${pendingConflicts.size} note(s) changed on both sides ($sample). Choose which version to keep."
                    } else {
                        "共有 ${pendingConflicts.size} 篇笔记在本地文件与 Holm 内同时被修改（$sample）。请选择保留哪一侧的内容。"
                    },
                )
            },
            confirmButton = {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    TextButton(
                        onClick = {
                            showConflictDialog = false
                            runSync(MarkdownConflictChoiceUi.PREFER_FILE)
                        },
                    ) {
                        Text(if (isEnglish) "Keep File" else "以文件为准")
                    }
                    Button(
                        onClick = {
                            showConflictDialog = false
                            runSync(MarkdownConflictChoiceUi.PREFER_HOLM)
                        },
                    ) {
                        Text(if (isEnglish) "Keep Holm" else "以 Holm 为准")
                    }
                }
            },
            dismissButton = {
                TextButton(onClick = { showConflictDialog = false }) {
                    Text(if (isEnglish) "Skip" else "跳过冲突项")
                }
            },
        )
    }
}

@Composable
private fun SyncStatCell(label: String, count: Int, modifier: Modifier = Modifier) {
    Column(modifier = modifier) {
        Text(
            text = count.toString(),
            style = MaterialTheme.typography.titleLarge,
            fontWeight = FontWeight.SemiBold,
        )
        Text(
            text = label,
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun SyncNoticeBanner(text: String, isError: Boolean) {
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
