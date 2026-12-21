package app.holm.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

/**
 * Shared constants for 0-second deterministic layout editing on Android (INV-9, INV-11).
 */
object DirectLayoutEditorDefaults {
    /** Unified undo snackbar/toast duration for layout tweaks (5,000 ms). */
    const val LAYOUT_UNDO_DURATION_MS: Long = 5_000L
    const val MAX_BLOCK_TITLE_CHARS: Int = 64
    val SUPPORTED_GRID_COLUMNS: List<Int> = listOf(2, 3, 4)
}

enum class LayoutPageMode(val wireName: String) {
    SINGLE_COLUMN("single_column"),
    TWO_COLUMN("two_column"),
    SPLIT("split"),
    ;

    fun label(isChinese: Boolean): String = when (this) {
        SINGLE_COLUMN -> if (isChinese) "单列" else "Single column"
        TWO_COLUMN -> if (isChinese) "双列" else "Two columns"
        SPLIT -> if (isChinese) "分栏" else "Split view"
    }
}

enum class LayoutColumnPlacement(val wireName: String) {
    LEFT("left"),
    RIGHT("right"),
    FULL("full"),
    ;

    fun label(isChinese: Boolean): String = when (this) {
        LEFT -> if (isChinese) "左栏" else "Left"
        RIGHT -> if (isChinese) "右栏" else "Right"
        FULL -> if (isChinese) "通栏" else "Full width"
    }
}

enum class LayoutChartKind(val wireName: String) {
    BAR("bar"),
    HORIZONTAL_BAR("horizontal_bar"),
    LINE("line"),
    AREA("area"),
    PIE("pie"),
    ;

    fun label(isChinese: Boolean): String = when (this) {
        BAR -> if (isChinese) "柱状图" else "Bar"
        HORIZONTAL_BAR -> if (isChinese) "条形图" else "Horizontal bar"
        LINE -> if (isChinese) "折线图" else "Line"
        AREA -> if (isChinese) "面积图" else "Area"
        PIE -> if (isChinese) "饼图" else "Pie"
    }
}

sealed interface DirectLayoutTweakAction {
    data class MoveUp(val nodeId: String) : DirectLayoutTweakAction
    data class MoveDown(val nodeId: String) : DirectLayoutTweakAction
    data class SetPageLayout(val layout: LayoutPageMode) : DirectLayoutTweakAction
    data class SetNodeColumn(val nodeId: String, val column: LayoutColumnPlacement) : DirectLayoutTweakAction
    data class RenameNode(val nodeId: String, val newTitle: String) : DirectLayoutTweakAction
    data class RemoveNode(val nodeId: String) : DirectLayoutTweakAction
    data class SetGridColumns(val nodeId: String, val columns: Int) : DirectLayoutTweakAction
    data class SetChartType(val nodeId: String, val chartType: LayoutChartKind) : DirectLayoutTweakAction
}

data class DirectLayoutBlockInfo(
    val id: String,
    val displayTitle: String,
    val isTopLevelPageChild: Boolean,
    val canMoveUp: Boolean,
    val canMoveDown: Boolean,
    val isOnlyPageBlock: Boolean,
    val supportsRename: Boolean = true,
    val supportsGridColumns: Boolean = false,
    val currentGridColumns: Int? = null,
    val supportsChartType: Boolean = false,
    val currentChartType: LayoutChartKind? = null,
    val currentColumn: LayoutColumnPlacement? = null,
)

data class DirectLayoutUndoNotice(
    val message: String,
    val actionLabel: String,
    val previousRevId: String,
    val durationMs: Long = DirectLayoutEditorDefaults.LAYOUT_UNDO_DURATION_MS,
)

object DirectLayoutValidator {
    fun validateTitle(raw: String, isChinese: Boolean): Result<String> {
        val trimmed = raw.trim()
        if (trimmed.isEmpty()) {
            return Result.failure(
                IllegalArgumentException(if (isChinese) "标题不能为空" else "Title cannot be empty.")
            )
        }
        if (trimmed.codePointCount(0, trimmed.length) > DirectLayoutEditorDefaults.MAX_BLOCK_TITLE_CHARS) {
            return Result.failure(
                IllegalArgumentException(
                    if (isChinese) {
                        "标题长度不能超过 ${DirectLayoutEditorDefaults.MAX_BLOCK_TITLE_CHARS} 个字符"
                    } else {
                        "Title must be ${DirectLayoutEditorDefaults.MAX_BLOCK_TITLE_CHARS} characters or fewer."
                    }
                )
            )
        }
        return Result.success(trimmed)
    }

    fun guardRemove(block: DirectLayoutBlockInfo, isChinese: Boolean): String? {
        return if (block.isOnlyPageBlock) {
            if (isChinese) {
                "页面至少需要保留一个内容区块，无法删除最后一个区块"
            } else {
                "Keep at least one block on this page."
            }
        } else {
            null
        }
    }
}

/**
 * Compact toolbar toggle for entering/leaving lightweight layout adjustment mode.
 */
@Composable
fun DirectLayoutToggleButton(
    isEditing: Boolean,
    isChinese: Boolean,
    onToggle: () -> Unit,
    modifier: Modifier = Modifier,
) {
    OutlinedButton(
        onClick = onToggle,
        modifier = modifier,
    ) {
        Icon(
            imageVector = if (isEditing) Icons.Default.Check else Icons.Default.Edit,
            contentDescription = null,
            modifier = Modifier.size(16.dp),
        )
        Spacer(modifier = Modifier.width(6.dp))
        Text(
            text = if (isEditing) {
                if (isChinese) "完成布局" else "Done"
            } else {
                if (isChinese) "调整布局" else "Adjust layout"
            },
            style = MaterialTheme.typography.labelLarge,
        )
    }
}

/**
 * Page-level layout adjustment bar shown ONLY when [isEditing] is true.
 * Renders nothing in normal browse mode (0 visual noise). All spacing strictly in `dp` (INV-11).
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun DirectLayoutToolbarBar(
    isEditing: Boolean,
    currentLayout: LayoutPageMode,
    errorMessage: String?,
    isChinese: Boolean,
    onAction: (DirectLayoutTweakAction) -> Unit,
    onDismissError: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val reduceMotion = rememberHolmReducedMotion()
    val fadeMs = HolmReducedMotion.durationMillis(160, reduceMotion)

    AnimatedVisibility(
        visible = isEditing,
        enter = fadeIn(animationSpec = tween(durationMillis = fadeMs)),
        exit = fadeOut(animationSpec = tween(durationMillis = fadeMs)),
        modifier = modifier,
    ) {
        Surface(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 8.dp),
            shape = RoundedCornerShape(14.dp),
            tonalElevation = 2.dp,
            color = MaterialTheme.colorScheme.surfaceVariant,
        ) {
            Column(
                modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        text = if (isChinese) "调整布局 · 即时生效，5 秒内可撤回" else "Layout mode · Instant, 5s undo",
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }

                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    listOf(LayoutPageMode.SINGLE_COLUMN, LayoutPageMode.TWO_COLUMN).forEach { mode ->
                        FilterChip(
                            selected = currentLayout == mode,
                            onClick = { onAction(DirectLayoutTweakAction.SetPageLayout(mode)) },
                            label = { Text(mode.label(isChinese)) },
                        )
                    }
                }

                if (!errorMessage.isNullOrBlank()) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(8.dp))
                            .background(MaterialTheme.colorScheme.errorContainer)
                            .padding(horizontal = 10.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Default.Warning,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.error,
                            modifier = Modifier.size(16.dp),
                        )
                        Text(
                            text = errorMessage,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onErrorContainer,
                            modifier = Modifier.weight(1f),
                        )
                        IconButton(
                            onClick = onDismissError,
                            modifier = Modifier.size(24.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Default.Close,
                                contentDescription = if (isChinese) "关闭提示" else "Dismiss",
                                modifier = Modifier.size(16.dp),
                            )
                        }
                    }
                }
            }
        }
    }
}

/**
 * Wraps a content block and attaches an inline overflow menu strictly when [isEditing] is true.
 * Browse mode stays 100% clean with zero borders, handles, or chrome.
 */
@Composable
fun DirectLayoutBlockContainer(
    isEditing: Boolean,
    block: DirectLayoutBlockInfo,
    isChinese: Boolean,
    onAction: (DirectLayoutTweakAction) -> Unit,
    onGuardError: (String) -> Unit,
    modifier: Modifier = Modifier,
    content: @Composable BoxScope.() -> Unit,
) {
    var menuExpanded by remember(block.id) { mutableStateOf(false) }
    var showRenameDialog by remember(block.id) { mutableStateOf(false) }
    var renameDraft by remember(block.id, block.displayTitle) { mutableStateOf(block.displayTitle) }
    var renameError by remember(block.id) { mutableStateOf<String?>(null) }
    var showDeleteConfirm by remember(block.id) { mutableStateOf(false) }

    Box(modifier = modifier) {
        content()

        if (isEditing) {
            Box(
                modifier = Modifier
                    .align(Alignment.TopEnd)
                    .padding(6.dp),
            ) {
                Surface(
                    shape = CircleShape,
                    tonalElevation = 2.dp,
                    modifier = Modifier
                        .size(32.dp)
                        .border(
                            width = 1.dp,
                            color = MaterialTheme.colorScheme.outlineVariant,
                            shape = CircleShape,
                        ),
                ) {
                    IconButton(onClick = { menuExpanded = true }) {
                        Icon(
                            imageVector = Icons.Default.MoreVert,
                            contentDescription = if (isChinese) "调整${block.displayTitle}" else "Adjust ${block.displayTitle}",
                            modifier = Modifier.size(18.dp),
                        )
                    }
                }

                DropdownMenu(
                    expanded = menuExpanded,
                    onDismissRequest = { menuExpanded = false },
                ) {
                    if (block.canMoveUp) {
                        DropdownMenuItem(
                            text = { Text(if (isChinese) "上移" else "Move up") },
                            leadingIcon = { Icon(Icons.Default.KeyboardArrowUp, contentDescription = null) },
                            onClick = {
                                menuExpanded = false
                                onAction(DirectLayoutTweakAction.MoveUp(block.id))
                            },
                        )
                    }
                    if (block.canMoveDown) {
                        DropdownMenuItem(
                            text = { Text(if (isChinese) "下移" else "Move down") },
                            leadingIcon = { Icon(Icons.Default.KeyboardArrowDown, contentDescription = null) },
                            onClick = {
                                menuExpanded = false
                                onAction(DirectLayoutTweakAction.MoveDown(block.id))
                            },
                        )
                    }

                    if (block.isTopLevelPageChild) {
                        HorizontalDivider()
                        LayoutColumnPlacement.entries.forEach { placement ->
                            DropdownMenuItem(
                                text = {
                                    Text(
                                        text = if (isChinese) {
                                            "放至${placement.label(true)}"
                                        } else {
                                            "Place: ${placement.label(false)}"
                                        },
                                        fontWeight = if (block.currentColumn == placement) FontWeight.SemiBold else FontWeight.Normal,
                                    )
                                },
                                trailingIcon = if (block.currentColumn == placement) {
                                    { Icon(Icons.Default.Check, contentDescription = null, modifier = Modifier.size(16.dp)) }
                                } else {
                                    null
                                },
                                onClick = {
                                    menuExpanded = false
                                    onAction(DirectLayoutTweakAction.SetNodeColumn(block.id, placement))
                                },
                            )
                        }
                    }

                    if (block.supportsRename) {
                        HorizontalDivider()
                        DropdownMenuItem(
                            text = { Text(if (isChinese) "重命名" else "Rename") },
                            leadingIcon = { Icon(Icons.Default.Edit, contentDescription = null) },
                            onClick = {
                                menuExpanded = false
                                renameDraft = block.displayTitle
                                renameError = null
                                showRenameDialog = true
                            },
                        )
                    }

                    if (block.supportsGridColumns) {
                        HorizontalDivider()
                        DirectLayoutEditorDefaults.SUPPORTED_GRID_COLUMNS.forEach { cols ->
                            DropdownMenuItem(
                                text = { Text(if (isChinese) "$cols 列显示" else "$cols columns") },
                                trailingIcon = if (block.currentGridColumns == cols) {
                                    { Icon(Icons.Default.Check, contentDescription = null, modifier = Modifier.size(16.dp)) }
                                } else {
                                    null
                                },
                                onClick = {
                                    menuExpanded = false
                                    onAction(DirectLayoutTweakAction.SetGridColumns(block.id, cols))
                                },
                            )
                        }
                    }

                    if (block.supportsChartType) {
                        HorizontalDivider()
                        LayoutChartKind.entries.forEach { chartKind ->
                            DropdownMenuItem(
                                text = { Text(chartKind.label(isChinese)) },
                                trailingIcon = if (block.currentChartType == chartKind) {
                                    { Icon(Icons.Default.Check, contentDescription = null, modifier = Modifier.size(16.dp)) }
                                } else {
                                    null
                                },
                                onClick = {
                                    menuExpanded = false
                                    onAction(DirectLayoutTweakAction.SetChartType(block.id, chartKind))
                                },
                            )
                        }
                    }

                    HorizontalDivider()
                    DropdownMenuItem(
                        text = {
                            Text(
                                text = if (isChinese) "移除区块" else "Remove block",
                                color = MaterialTheme.colorScheme.error,
                            )
                        },
                        leadingIcon = {
                            Icon(
                                Icons.Default.Delete,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.error,
                            )
                        },
                        onClick = {
                            menuExpanded = false
                            val guardMsg = DirectLayoutValidator.guardRemove(block, isChinese)
                            if (guardMsg != null) {
                                onGuardError(guardMsg)
                            } else {
                                showDeleteConfirm = true
                            }
                        },
                    )
                }
            }
        }
    }

    if (showRenameDialog) {
        AlertDialog(
            onDismissRequest = { showRenameDialog = false },
            title = { Text(if (isChinese) "重命名区块" else "Rename block") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    OutlinedTextField(
                        value = renameDraft,
                        onValueChange = {
                            renameDraft = it
                            renameError = null
                        },
                        label = { Text(if (isChinese) "区块标题" else "Block title") },
                        singleLine = true,
                        isError = renameError != null,
                    )
                    if (renameError != null) {
                        Text(
                            text = renameError ?: "",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.error,
                        )
                    } else {
                        Text(
                            text = if (isChinese) {
                                "最多 ${DirectLayoutEditorDefaults.MAX_BLOCK_TITLE_CHARS} 个字符。"
                            } else {
                                "Up to ${DirectLayoutEditorDefaults.MAX_BLOCK_TITLE_CHARS} characters."
                            },
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        DirectLayoutValidator.validateTitle(renameDraft, isChinese)
                            .onSuccess { cleanTitle ->
                                showRenameDialog = false
                                onAction(DirectLayoutTweakAction.RenameNode(block.id, cleanTitle))
                            }
                            .onFailure { err ->
                                renameError = err.message
                            }
                    },
                ) {
                    Text(if (isChinese) "保存" else "Save")
                }
            },
            dismissButton = {
                TextButton(onClick = { showRenameDialog = false }) {
                    Text(if (isChinese) "取消" else "Cancel")
                }
            },
        )
    }

    if (showDeleteConfirm) {
        AlertDialog(
            onDismissRequest = { showDeleteConfirm = false },
            title = { Text(if (isChinese) "确认移除该区块？" else "Remove this block?") },
            text = {
                Text(
                    if (isChinese) {
                        "将移除「${block.displayTitle}」，可在 5 秒内撤回或从版本历史恢复。原有记录和动作流程不会丢失。"
                    } else {
                        "\"${block.displayTitle}\" will be removed. You can undo within 5 seconds or restore from History."
                    }
                )
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        showDeleteConfirm = false
                        onAction(DirectLayoutTweakAction.RemoveNode(block.id))
                    },
                ) {
                    Text(
                        text = if (isChinese) "移除" else "Remove",
                        color = MaterialTheme.colorScheme.error,
                    )
                }
            },
            dismissButton = {
                TextButton(onClick = { showDeleteConfirm = false }) {
                    Text(if (isChinese) "取消" else "Cancel")
                }
            },
        )
    }
}
