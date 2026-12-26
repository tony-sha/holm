package app.holm.shaper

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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.holm.R
import app.holm.agent.AgentHumanCopy
import app.holm.agent.AgentSandboxPreview
import app.holm.agent.HolmAgentSession
import app.holm.agent.SessionEntryMode
import app.holm.agent.dismissKeyboardOnOutsideTap
import app.holm.agent.rememberDismissKeyboardOnScrollConnection
import app.holm.modelhub.ReasoningEffortPill
import app.holm.network.ModelReasoningCapability
import app.holm.primitives.ArenaCallbacks
import app.holm.primitives.ArenaRenderer
import app.holm.theme.HolmThemeTokens
import app.holm.theme.LocalHolmTheme
import app.holm.ui.localizedChangeScopeLabel
import app.holm.ui.toKotlin
import uniffi.holm_ffi.FfiResolvedArena
import uniffi.holm_ffi.FfiShapeMode

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ShaperSheet(
    controller: ShaperController,
    activeIslandId: String?,
    initialPrompt: String = "",
    engine: app.holm.core.HolmAndroidEngine? = null,
    agentPreview: AgentSandboxPreview? = null,
    onOpenHistory: (() -> Unit)? = null,
    onNewConversation: (() -> Unit)? = null,
    onOpenModelSettings: () -> Unit,
    onConfirmAgentPreview: ((String) -> Unit)? = null,
    onDiscardAgentPreview: ((String) -> Unit)? = null,
    onCommitApplied: (newIslandId: String) -> Unit,
    onDismiss: () -> Unit,
    onCommitClick: () -> Unit,
    agentSession: HolmAgentSession? = null,
    reasoningCapability: ModelReasoningCapability? = null,
    currentReasoningEffort: String? = null,
    onSelectReasoningEffort: ((String?) -> Unit)? = null,
    initialShowMemoryManager: Boolean = false,
) {
    val uiState by controller.state.collectAsState()
    val sessionState = if (agentSession != null) agentSession.state.collectAsState().value else null
    val effectivePreview = agentPreview ?: sessionState?.pendingSandboxPreview
    val theme = LocalHolmTheme.current
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = false)
    val isChinese = remember { java.util.Locale.getDefault().language.startsWith("zh") }
    val focusManager = LocalFocusManager.current
    val keyboardController = LocalSoftwareKeyboardController.current
    val scrollDismissConnection = rememberDismissKeyboardOnScrollConnection(focusManager, keyboardController)
    val promptFocusRequester = remember { FocusRequester() }
    val injectedMemories = sessionState?.lastInjectedMemories ?: emptyList()
    val memorySuggestion = sessionState?.pendingMemorySuggestion
    val focusedNodeId = sessionState?.focusedBlock?.nodeId?.takeIf { it.isNotBlank() }

    var createMode by remember(activeIslandId) { mutableStateOf(activeIslandId == null) }
    var nodeOnly by remember(activeIslandId, focusedNodeId) { mutableStateOf(focusedNodeId != null) }
    var prompt by remember(initialPrompt) { mutableStateOf(initialPrompt) }
    var showMemoryManager by remember(initialShowMemoryManager) {
        mutableStateOf(initialShowMemoryManager)
    }

    val entryMode = when {
        createMode || activeIslandId == null -> SessionEntryMode.CREATE_ISLAND
        nodeOnly && focusedNodeId != null -> SessionEntryMode.SHAPE_NODE
        else -> SessionEntryMode.SHAPE_ISLAND
    }
    val sessionRunning = sessionState?.isRunning == true
    val legacyRunning = uiState is ShaperUiState.Running
    val isBusy = sessionRunning || legacyRunning

    fun submitShape(text: String) {
        val trimmed = text.trim()
        if (trimmed.isBlank()) return
        if (agentSession != null) {
            agentSession.sendMessage(trimmed, entryModeOverride = entryMode)
            prompt = ""
        } else {
            val legacyMode = if (entryMode == SessionEntryMode.CREATE_ISLAND) {
                FfiShapeMode.CreateIsland
            } else {
                FfiShapeMode.PatchIsland(activeIslandId ?: "", null)
            }
            controller.startShape(legacyMode, trimmed)
        }
    }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .dismissKeyboardOnOutsideTap(focusManager, keyboardController)
                .nestedScroll(scrollDismissConnection)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            // Clean title bar strictly keeping ONLY: ✨ 塑岛, 历史回滚, 新对话 (Design v3 §1.2)
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Icon(Icons.Outlined.AutoAwesome, contentDescription = null, tint = theme.accent)
                    Text(
                        text = if (isChinese) "✨ 塑岛" else "✨ Shape",
                        style = MaterialTheme.typography.titleLarge,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
                Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    if (onOpenHistory != null && activeIslandId != null) {
                        TextButton(onClick = onOpenHistory) {
                            Text(if (isChinese) "历史回滚" else "History")
                        }
                    }
                    if (onNewConversation != null) {
                        TextButton(onClick = {
                            prompt = ""
                            onNewConversation()
                        }) {
                            Text(stringResource(R.string.shaper_new_conversation))
                        }
                    }
                }
            }

            ReasoningEffortPill(
                capability = reasoningCapability,
                currentEffort = currentReasoningEffort,
                onSelectEffort = { onSelectReasoningEffort?.invoke(it) },
                isChinese = isChinese,
            )

            if (injectedMemories.isNotEmpty() || memorySuggestion != null) {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (injectedMemories.isNotEmpty()) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(theme.cornerRadius))
                                .background(theme.accent.copy(alpha = 0.08f))
                                .padding(horizontal = 10.dp, vertical = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(
                                text = stringResource(R.string.shaper_memory_using, injectedMemories.size),
                                style = MaterialTheme.typography.labelSmall,
                                color = theme.textSecondary,
                                modifier = Modifier.weight(1f),
                            )
                            TextButton(onClick = { showMemoryManager = !showMemoryManager }) {
                                Text(stringResource(R.string.shaper_memory_manage))
                            }
                        }
                    }
                    if (memorySuggestion != null && agentSession != null) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(theme.cornerRadius))
                                .background(theme.accent.copy(alpha = 0.08f))
                                .border(1.dp, theme.accent.copy(alpha = 0.3f), RoundedCornerShape(theme.cornerRadius))
                                .padding(10.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Text(
                                text = if (isChinese) "记住这个习惯？" else "Remember this habit?",
                                style = MaterialTheme.typography.labelMedium,
                                color = theme.accent,
                            )
                            Text(
                                text = memorySuggestion.content,
                                style = MaterialTheme.typography.bodySmall,
                                color = theme.textPrimary,
                            )
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.End,
                            ) {
                                TextButton(onClick = { agentSession.dismissMemorySuggestion() }) {
                                    Text(if (isChinese) "不用了" else "Not now")
                                }
                                Button(onClick = { agentSession.acceptMemorySuggestion() }) {
                                    Text(if (isChinese) "记住" else "Remember")
                                }
                            }
                        }
                    }
                }
            }

            if (effectivePreview != null) {
                val changeLines = effectivePreview.changeLines
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(theme.cornerRadius))
                        .background(theme.accent.copy(alpha = 0.08f))
                        .border(1.dp, theme.accent.copy(alpha = 0.35f), RoundedCornerShape(theme.cornerRadius))
                        .padding(12.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        text = "[${effectivePreview.scopeLabel}] ${effectivePreview.summary}",
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        color = theme.textPrimary,
                    )
                    Text(
                        text = if (effectivePreview.dryRunPassed) {
                            if (isChinese) "检查完成，确认后即可应用。" else "Checks passed — ready to apply."
                        } else {
                            if (isChinese) "建议核对预览后再应用。" else "Please review preview before applying."
                        },
                        style = MaterialTheme.typography.labelSmall,
                        color = theme.textSecondary,
                    )
                    if (changeLines.isNotEmpty()) {
                        Text(
                            text = stringResource(R.string.shaper_changes_title),
                            style = MaterialTheme.typography.labelMedium,
                            color = theme.accent,
                        )
                        changeLines.take(8).forEach { line ->
                            Text(
                                text = "• $line",
                                style = MaterialTheme.typography.bodySmall,
                                color = theme.textPrimary,
                            )
                        }
                    }
                    if (effectivePreview.preservedRecordCount > 0) {
                        Text(
                            text = stringResource(R.string.shaper_preserved_records, effectivePreview.preservedRecordCount),
                            style = MaterialTheme.typography.labelSmall,
                            color = theme.textSecondary,
                        )
                    }
                    if (effectivePreview.previewArena != null) {
                        Text(
                            text = stringResource(R.string.shaper_live_preview),
                            style = MaterialTheme.typography.labelMedium,
                            color = theme.accent,
                        )
                        ShaperPreviewArenaCard(arena = effectivePreview.previewArena)
                    }
                    if (onConfirmAgentPreview != null || onDiscardAgentPreview != null) {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            if (onDiscardAgentPreview != null) {
                                OutlinedButton(
                                    onClick = {
                                        // Item115 (B-ABANDON-RESIDUE-01): clear the
                                        // sheet's own draft alongside the preview.
                                        prompt = ""
                                        onDiscardAgentPreview(effectivePreview.previewId)
                                    },
                                    modifier = Modifier.weight(1f),
                                ) {
                                    Text(stringResource(R.string.shaper_discard))
                                }
                            }
                            if (agentSession != null) {
                                OutlinedButton(
                                    onClick = { promptFocusRequester.requestFocus() },
                                    modifier = Modifier.weight(1f),
                                ) {
                                    Text(stringResource(R.string.shaper_continue_refine))
                                }
                            }
                            if (onConfirmAgentPreview != null) {
                                Button(
                                    onClick = { onConfirmAgentPreview(effectivePreview.previewId) },
                                    modifier = Modifier.weight(1f),
                                ) {
                                    Text(stringResource(R.string.shaper_apply_changes))
                                }
                            }
                        }
                    }
                }
            }

            if (activeIslandId != null) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilterChip(
                        selected = !createMode && !(nodeOnly && focusedNodeId != null),
                        onClick = {
                            createMode = false
                            nodeOnly = false
                        },
                        label = { Text(stringResource(R.string.shaper_mode_patch)) },
                    )
                    if (focusedNodeId != null) {
                        FilterChip(
                            selected = !createMode && nodeOnly,
                            onClick = {
                                createMode = false
                                nodeOnly = true
                            },
                            label = { Text(stringResource(R.string.shaper_mode_node)) },
                        )
                    }
                    FilterChip(
                        selected = createMode,
                        onClick = { createMode = true },
                        label = { Text(stringResource(R.string.shaper_mode_create)) },
                    )
                }
            }

            OutlinedTextField(
                value = prompt,
                onValueChange = { prompt = it },
                placeholder = { Text(stringResource(R.string.shaper_prompt_hint)) },
                minLines = 3,
                maxLines = 6,
                modifier = Modifier
                    .fillMaxWidth()
                    .focusRequester(promptFocusRequester),
            )

            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Button(
                    onClick = { submitShape(prompt) },
                    enabled = prompt.isNotBlank() && !isBusy,
                    modifier = Modifier.weight(1f),
                ) {
                    Text(stringResource(R.string.shaper_run))
                }
                OutlinedButton(onClick = onOpenModelSettings) {
                    Text(stringResource(R.string.menu_model_settings))
                }
            }

            if (sessionRunning) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                    modifier = Modifier.padding(vertical = 8.dp),
                ) {
                    CircularProgressIndicator()
                    Text(
                        text = sessionState?.statusLabel ?: stringResource(R.string.shaper_running, 1),
                        style = MaterialTheme.typography.bodyMedium,
                        color = theme.textPrimary,
                    )
                }
            } else when (val s = uiState) {
                ShaperUiState.Idle -> Unit

                ShaperUiState.MissingModel -> {
                    CapabilityCard(
                        title = stringResource(R.string.shaper_no_model_title),
                        body = stringResource(R.string.shaper_no_model_body),
                        actionLabel = stringResource(R.string.shaper_open_model_settings),
                        onAction = onOpenModelSettings,
                    )
                }

                is ShaperUiState.Running -> {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                        modifier = Modifier.padding(vertical = 8.dp),
                    ) {
                        CircularProgressIndicator()
                        Text(
                            text = stringResource(R.string.shaper_running, s.attempt),
                            style = MaterialTheme.typography.bodyMedium,
                        )
                    }
                }

                is ShaperUiState.Unsupported -> {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(theme.cornerRadius))
                            .background(theme.accent.copy(alpha = 0.08f))
                            .border(1.dp, theme.accent.copy(alpha = 0.35f), RoundedCornerShape(theme.cornerRadius))
                            .padding(14.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Icon(Icons.Outlined.Info, contentDescription = null, tint = theme.accent)
                            Spacer(Modifier.width(6.dp))
                            Text(
                                text = stringResource(R.string.shaper_unsupported_title),
                                style = MaterialTheme.typography.titleMedium,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                        Text(s.reason, style = MaterialTheme.typography.bodyMedium, color = theme.textSecondary)
                        if (s.alternatives.isNotEmpty()) {
                            Text(
                                stringResource(R.string.shaper_unsupported_note),
                                style = MaterialTheme.typography.labelLarge,
                            )
                            s.alternatives.forEach { alt ->
                                OutlinedButton(
                                    onClick = {
                                        prompt = alt.prompt
                                        submitShape(alt.prompt)
                                    },
                                    modifier = Modifier.fillMaxWidth(),
                                ) {
                                    Text(alt.label)
                                }
                            }
                        }
                    }
                }

                is ShaperUiState.Failed -> {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(theme.cornerRadius))
                            .background(theme.danger.copy(alpha = 0.08f))
                            .border(1.dp, theme.danger.copy(alpha = 0.4f), RoundedCornerShape(theme.cornerRadius))
                            .padding(14.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text(
                            stringResource(R.string.shaper_failed_title),
                            style = MaterialTheme.typography.titleMedium,
                            color = theme.danger,
                        )
                        Text(s.message, style = MaterialTheme.typography.bodyMedium)
                    }
                }

                is ShaperUiState.PreviewReady -> {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(theme.cornerRadius))
                            .background(theme.bgSurface)
                            .border(1.5.dp, theme.accent, RoundedCornerShape(theme.cornerRadius))
                            .padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Text(
                            stringResource(R.string.shaper_preview_title),
                            style = MaterialTheme.typography.titleMedium,
                            color = theme.accent,
                            fontWeight = FontWeight.Bold,
                        )
                        Text(s.summary, style = MaterialTheme.typography.bodyMedium)
                        if (!s.degradationNote.isNullOrBlank()) {
                            Text(
                                s.degradationNote,
                                style = MaterialTheme.typography.labelSmall,
                                color = theme.warning,
                            )
                        }
                        val isEnglish = java.util.Locale.getDefault().language.startsWith("en")
                        s.changeItems.take(6).forEach { item ->
                            val scopeLabel = localizedChangeScopeLabel(item.scope, isEnglish)
                            Text(
                                "• [$scopeLabel] ${item.description}",
                                style = MaterialTheme.typography.labelSmall,
                                color = theme.textSecondary,
                            )
                        }
                        Text(
                            text = stringResource(R.string.shaper_live_preview),
                            style = MaterialTheme.typography.labelMedium,
                            color = theme.accent,
                        )
                        ShaperPreviewArenaCard(arena = s.previewArena)
                        Spacer(Modifier.height(4.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            OutlinedButton(
                                onClick = { controller.discardPreview() },
                                modifier = Modifier.weight(1f),
                            ) {
                                Text(stringResource(R.string.shaper_discard))
                            }
                            Button(
                                onClick = onCommitClick,
                                modifier = Modifier.weight(1f),
                            ) {
                                Text(stringResource(R.string.shaper_apply_changes))
                            }
                        }
                    }
                }
            }

            if (engine != null && (showMemoryManager || injectedMemories.isEmpty())) {
                ShaperNaturalMemorySection(engine = engine, latestPrompt = prompt)
            }
        }
    }
}

@Composable
private fun ShaperPreviewArenaCard(arena: FfiResolvedArena) {
    val theme = LocalHolmTheme.current
    val systemDark = isSystemInDarkTheme()
    val previewTokens = remember(arena.theme, systemDark, theme) {
        val candidateTheme = arena.theme?.toKotlin()
        if (candidateTheme != null) {
            HolmThemeTokens.resolve(candidateTheme, systemDark)
        } else {
            theme
        }
    }
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(8.dp))
            .background(previewTokens.bgCard)
            .padding(8.dp),
    ) {
        CompositionLocalProvider(LocalHolmTheme provides previewTokens) {
            ArenaRenderer(
                arena = arena,
                callbacks = ArenaCallbacks(
                    onAction = { _, _ -> },
                    onStateChange = { _, _ -> },
                ),
            )
        }
    }
}

@Composable
private fun ShaperNaturalMemorySection(
    engine: app.holm.core.HolmAndroidEngine,
    latestPrompt: String,
) {
    val context = androidx.compose.ui.platform.LocalContext.current
    val prefs = remember { context.getSharedPreferences("holm_shaper_memory", android.content.Context.MODE_PRIVATE) }
    var dismissedSlugs by remember {
        mutableStateOf(prefs.getStringSet("dismissed_slugs", emptySet())?.toSet() ?: emptySet())
    }
    var refreshTick by remember { mutableStateOf(0) }
    var draftText by remember { mutableStateOf("") }
    var selectedCategory by remember { mutableStateOf(uniffi.holm_ffi.FfiMemoryCategory.STYLE_LAYOUT) }
    var showEditor by remember { mutableStateOf(false) }
    var memories by remember { mutableStateOf<List<uniffi.holm_ffi.FfiShaperMemory>>(emptyList()) }
    var historyCandidates by remember { mutableStateOf<List<uniffi.holm_ffi.FfiOfflineMemoryCandidate>>(emptyList()) }
    var promptCandidates by remember { mutableStateOf<List<uniffi.holm_ffi.FfiOfflineMemoryCandidate>>(emptyList()) }
    val ioScope = rememberCoroutineScope()

    androidx.compose.runtime.LaunchedEffect(engine, refreshTick) {
        val loaded = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
            val mems = runCatching { engine.listShaperMemories(true) }.getOrDefault(emptyList())
            val cands = runCatching { engine.extractAllOfflineMemoryCandidates(6u) }.getOrDefault(emptyList())
            mems to cands
        }
        memories = loaded.first
        historyCandidates = loaded.second
    }

    // Extract prompt preferences only when the prompt changes after a pause (off main thread, zero SQLite).
    androidx.compose.runtime.LaunchedEffect(latestPrompt, refreshTick) {
        if (latestPrompt.isBlank()) {
            promptCandidates = emptyList()
            return@LaunchedEffect
        }
        kotlinx.coroutines.delay(250L)
        promptCandidates = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Default) {
            runCatching { engine.extractMemoryCandidatesFromPrompt(latestPrompt) }.getOrDefault(emptyList())
        }
    }

    val candidates = remember(memories, historyCandidates, promptCandidates, dismissedSlugs) {
        val savedSlugs = memories.map { it.keySlug }.toSet()
        (promptCandidates + historyCandidates)
            .distinctBy { it.keySlug }
            .filter { it.keySlug !in savedSlugs && it.keySlug !in dismissedSlugs }
    }

    val quickPresets = listOf(
        "紧凑双列" to ("默认采用紧凑双列布局" to uniffi.holm_ffi.FfiMemoryCategory.STYLE_LAYOUT),
        "人民币元" to ("金额单位默认使用人民币元（¥）" to uniffi.holm_ffi.FfiMemoryCategory.UNIT_THRESHOLD),
        "24 小时制" to ("时间显示使用 24 小时制" to uniffi.holm_ffi.FfiMemoryCategory.UNIT_THRESHOLD),
        "少文字多图表" to ("界面少文字、优先展示图表" to uniffi.holm_ffi.FfiMemoryCategory.STYLE_LAYOUT),
        "优先暗色" to ("优先使用暗色外观" to uniffi.holm_ffi.FfiMemoryCategory.STYLE_LAYOUT),
        "建筑蓝图" to ("偏好「建筑蓝图」视觉风格" to uniffi.holm_ffi.FfiMemoryCategory.STYLE_LAYOUT),
    )

    fun inferCat(text: String): uniffi.holm_ffi.FfiMemoryCategory {
        val l = text.lowercase()
        return when {
            listOf("元", "人民币", "美元", "货币", "金额", "24", "小时", "分钟", "单位", "阈值").any { it in l } ->
                uniffi.holm_ffi.FfiMemoryCategory.UNIT_THRESHOLD
            listOf("风格", "主题", "蓝图", "复古", "手账", "胶片", "紧凑", "双列", "图表", "暗色", "深色").any { it in l } ->
                uniffi.holm_ffi.FfiMemoryCategory.STYLE_LAYOUT
            else -> uniffi.holm_ffi.FfiMemoryCategory.FAVORITE_INSTRUCTION
        }
    }

    fun toOfflineCat(cat: uniffi.holm_ffi.FfiMemoryCategory): uniffi.holm_ffi.FfiOfflineMemoryCategory = when (cat) {
        uniffi.holm_ffi.FfiMemoryCategory.STYLE_LAYOUT -> uniffi.holm_ffi.FfiOfflineMemoryCategory.STYLE_LAYOUT
        uniffi.holm_ffi.FfiMemoryCategory.UNIT_THRESHOLD -> uniffi.holm_ffi.FfiOfflineMemoryCategory.UNIT_THRESHOLD
        uniffi.holm_ffi.FfiMemoryCategory.FAVORITE_INSTRUCTION -> uniffi.holm_ffi.FfiOfflineMemoryCategory.FAVORITE_INSTRUCTION
    }

    fun fromOfflineCat(cat: uniffi.holm_ffi.FfiOfflineMemoryCategory): uniffi.holm_ffi.FfiMemoryCategory = when (cat) {
        uniffi.holm_ffi.FfiOfflineMemoryCategory.STYLE_LAYOUT -> uniffi.holm_ffi.FfiMemoryCategory.STYLE_LAYOUT
        uniffi.holm_ffi.FfiOfflineMemoryCategory.UNIT_THRESHOLD -> uniffi.holm_ffi.FfiMemoryCategory.UNIT_THRESHOLD
        uniffi.holm_ffi.FfiOfflineMemoryCategory.FAVORITE_INSTRUCTION -> uniffi.holm_ffi.FfiMemoryCategory.FAVORITE_INSTRUCTION
    }

    fun categoryLabel(cat: uniffi.holm_ffi.FfiMemoryCategory): String = when (cat) {
        uniffi.holm_ffi.FfiMemoryCategory.STYLE_LAYOUT -> "审美与布局"
        uniffi.holm_ffi.FfiMemoryCategory.UNIT_THRESHOLD -> "单位与阈值"
        uniffi.holm_ffi.FfiMemoryCategory.FAVORITE_INSTRUCTION -> "常用指令收藏"
    }

    val theme = LocalHolmTheme.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = 8.dp)
            .clip(RoundedCornerShape(theme.cornerRadius))
            .background(theme.bgSurface)
            .border(1.dp, theme.border, RoundedCornerShape(theme.cornerRadius))
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text("偏好记忆", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
            TextButton(onClick = { showEditor = !showEditor }) {
                Text(if (showEditor) "收起" else "新增偏好")
            }
        }

        if (candidates.isNotEmpty()) {
            Text("为你发现的偏好", style = MaterialTheme.typography.labelMedium, color = theme.accent)
            candidates.forEach { cand ->
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(10.dp))
                        .background(theme.accent.copy(alpha = 0.08f))
                        .padding(10.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(cand.contentZh, style = MaterialTheme.typography.bodySmall, color = theme.textPrimary)
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(cand.reasonZh, style = MaterialTheme.typography.labelSmall, color = theme.textSecondary)
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            TextButton(onClick = {
                                val next = dismissedSlugs + cand.keySlug
                                dismissedSlugs = next
                                prefs.edit().putStringSet("dismissed_slugs", next).apply()
                            }) { Text("忽略") }
                            Button(onClick = {
                                ioScope.launch {
                                    withContext(Dispatchers.IO) {
                                        runCatching {
                                            engine.upsertShaperMemory(
                                                category = fromOfflineCat(cand.category),
                                                keySlug = cand.keySlug,
                                                content = cand.contentZh,
                                                enabled = true,
                                            )
                                        }
                                    }
                                    refreshTick++
                                }
                            }) { Text("记住") }
                        }
                    }
                }
            }
        }

        if (showEditor) {
            OutlinedTextField(
                value = draftText,
                onValueChange = {
                    draftText = it
                    selectedCategory = inferCat(it)
                },
                placeholder = { Text("一句话告诉 Holm 你的偏好，如：默认用建筑蓝图风格、金额用人民币元") },
                minLines = 2,
                maxLines = 4,
                modifier = Modifier.fillMaxWidth(),
            )
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                quickPresets.forEach { (label, pair) ->
                    FilterChip(
                        selected = draftText == pair.first,
                        onClick = {
                            draftText = pair.first
                            selectedCategory = pair.second
                        },
                        label = { Text(label) },
                    )
                }
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.End,
            ) {
                Button(
                    enabled = draftText.isNotBlank(),
                    onClick = {
                        val content = draftText.trim()
                        val cat = selectedCategory
                        draftText = ""
                        showEditor = false
                        ioScope.launch {
                            withContext(Dispatchers.IO) {
                                val slug = engine.autoMemoryKeySlug(toOfflineCat(cat), content)
                                runCatching {
                                    engine.upsertShaperMemory(
                                        category = cat,
                                        keySlug = slug,
                                        content = content,
                                        enabled = true,
                                    )
                                }
                            }
                            refreshTick++
                        }
                    },
                ) { Text("记住这条偏好") }
            }
        }

        memories.forEach { mem ->
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(10.dp))
                    .background(theme.bgCard)
                    .padding(horizontal = 10.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                androidx.compose.material3.Switch(
                    checked = mem.enabled,
                    onCheckedChange = { enabled ->
                        ioScope.launch {
                            withContext(Dispatchers.IO) {
                                runCatching {
                                    engine.upsertShaperMemory(
                                        memoryId = mem.memoryId,
                                        category = mem.category,
                                        keySlug = mem.keySlug,
                                        content = mem.content,
                                        enabled = enabled,
                                    )
                                }
                            }
                            refreshTick++
                        }
                    },
                )
                Column(modifier = Modifier.weight(1f)) {
                    Text(mem.content, style = MaterialTheme.typography.bodySmall, color = theme.textPrimary)
                    Text(categoryLabel(mem.category), style = MaterialTheme.typography.labelSmall, color = theme.textSecondary)
                }
                TextButton(onClick = {
                    ioScope.launch {
                        withContext(Dispatchers.IO) {
                            runCatching { engine.deleteShaperMemory(mem.memoryId) }
                        }
                        refreshTick++
                    }
                }) { Text("删除") }
            }
        }
    }
}

@Composable
private fun CapabilityCard(
    title: String,
    body: String,
    actionLabel: String,
    onAction: () -> Unit,
) {
    val theme = LocalHolmTheme.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(theme.cornerRadius))
            .background(theme.accent.copy(alpha = 0.08f))
            .border(1.dp, theme.accent.copy(alpha = 0.35f), RoundedCornerShape(theme.cornerRadius))
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(title, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
        Text(body, style = MaterialTheme.typography.bodyMedium, color = theme.textSecondary)
        TextButton(onClick = onAction) {
            Text(actionLabel)
        }
    }
}
