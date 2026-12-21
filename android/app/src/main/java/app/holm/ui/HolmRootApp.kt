package app.holm.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.CloudSync
import androidx.compose.material.icons.outlined.Dashboard
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Download
import androidx.compose.material.icons.outlined.History
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.Inbox
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material.icons.outlined.Notifications
import androidx.compose.material.icons.outlined.Palette
import androidx.compose.material.icons.outlined.QrCodeScanner
import androidx.compose.material.icons.outlined.Share
import androidx.compose.material.icons.outlined.SmartToy
import androidx.compose.material.icons.outlined.SwapVert
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.holm.R
import app.holm.agent.AgentTalkBar
import app.holm.agent.RoutineInboxSheet
import app.holm.media.Tier2ImageConfirmDialog
import app.holm.modelhub.ModelSettingsSheet
import app.holm.primitives.ArenaCallbacks
import app.holm.primitives.ArenaRenderer
import app.holm.primitives.IconMapper
import app.holm.qr.QrScannerSheet
import app.holm.quickcapture.QuickCaptureBar
import app.holm.quickcapture.QuickCaptureConstants
import app.holm.reminders.RemindersSheet
import app.holm.shaper.EvolutionStorySheet
import app.holm.shaper.ShaperSheet
import app.holm.sync.SyncSettingsSheet
import app.holm.theme.HolmThemeTokens
import app.holm.theme.LocalHolmTheme
import app.holm.theme.ThemePackSheet
import app.holm.theme.ThemeStudioSheet
import app.holm.today.TodaySpaceScreen
import app.holm.widget.HolmDynamicShortcuts
import app.holm.widget.HolmWidgetUpdater
import kotlinx.coroutines.withTimeoutOrNull
import uniffi.holm_ffi.FfiDropDataFormat
import uniffi.holm_ffi.FfiHtmlExportMode
import uniffi.holm_ffi.FfiMarkdownConflictPolicy
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HolmRootApp(
    viewModel: HolmViewModel,
    hasCameraPermission: Boolean,
    onRequestCameraPermission: () -> Unit,
    onRequestNotificationPermission: () -> Unit,
    onImportIslandFile: () -> Unit,
    onExportHtml: (FfiHtmlExportMode) -> Unit,
    onExportPackageJson: () -> Unit,
    onExportSyncBlob: (includeGlobalPrefsV2: Boolean) -> Unit,
    onImportSyncBlob: () -> Unit,
) {
    val state by viewModel.state.collectAsState()
    val agentState by viewModel.agentSession.state.collectAsState()
    val context = LocalContext.current
    val systemDark = isSystemInDarkTheme()
    val tokens = remember(state.effectiveTheme, systemDark) {
        HolmThemeTokens.resolve(state.effectiveTheme, systemDark)
    }

    val snackbarHostState = remember { SnackbarHostState() }
    val undoLabel = stringResource(R.string.action_undo)
    val undoneToast = stringResource(R.string.toast_record_undone)
    val savedToast = stringResource(R.string.toast_record_saved)
    val seedsRestoredMsg = stringResource(R.string.hub_seeds_restored)
    val importSuccessFmt = stringResource(R.string.import_success)
    val rolledBackFmt = stringResource(R.string.history_rolled_back)

    LaunchedEffect(state.undoTicket) {
        val ticket = state.undoTicket ?: return@LaunchedEffect
        val result = snackbarHostState.showSnackbar(
            message = ticket.message,
            actionLabel = undoLabel,
            duration = SnackbarDuration.Short,
        )
        if (result == SnackbarResult.ActionPerformed) {
            viewModel.undoQuickLog(undoneToast)
        } else {
            viewModel.clearUndo()
        }
    }

    LaunchedEffect(state.bannerMessage, state.errorMessage, state.pendingDeepLinkNotice) {
        val msg = state.errorMessage ?: state.pendingDeepLinkNotice ?: state.bannerMessage ?: return@LaunchedEffect
        snackbarHostState.showSnackbar(msg, duration = SnackbarDuration.Short)
        viewModel.clearMessages()
    }

    LaunchedEffect(state.islands, state.activeIslandId) {
        if (state.islands.isNotEmpty()) {
            HolmDynamicShortcuts.publish(context, state.islands)
        }
        HolmWidgetUpdater.updateSnapshotAndRefresh(context, viewModel.buildWidgetSnapshot())
    }

    var importMenuExpanded by remember { mutableStateOf(false) }
    var shareMenuExpanded by remember { mutableStateOf(false) }
    var moreMenuExpanded by remember { mutableStateOf(false) }
    var reorderMenuExpanded by remember { mutableStateOf(false) }

    val isChineseLocale = remember { Locale.getDefault().language.startsWith("zh") }
    val sensoryEngine = rememberHolmSensoryEngine()
    val layoutUndoLabel = stringResource(R.string.layout_undo_action)

    LaunchedEffect(context) {
        viewModel.attachAppContext(context)
    }

    LaunchedEffect(state.layoutUndoPrevRevId, state.layoutUndoMessage) {
        val revId = state.layoutUndoPrevRevId ?: return@LaunchedEffect
        val message = state.layoutUndoMessage ?: return@LaunchedEffect
        val res = withTimeoutOrNull(QuickCaptureConstants.LAYOUT_UNDO_DURATION_MS) {
            snackbarHostState.showSnackbar(
                message = message,
                actionLabel = layoutUndoLabel,
                duration = SnackbarDuration.Indefinite,
            )
        }
        if (res == SnackbarResult.ActionPerformed && state.layoutUndoPrevRevId == revId) {
            viewModel.undoLayoutTweak()
        } else if (state.layoutUndoPrevRevId == revId) {
            viewModel.dismissLayoutUndo()
        }
    }

    CompositionLocalProvider(LocalHolmTheme provides tokens) {
        MaterialTheme(
            colorScheme = tokens.toMaterialColorScheme(),
            typography = tokens.toMaterialTypography(),
        ) {
            Scaffold(
                containerColor = tokens.bgSurface,
                snackbarHost = { SnackbarHost(snackbarHostState) },
                topBar = {
                    TopAppBar(
                        colors = TopAppBarDefaults.topAppBarColors(
                            containerColor = tokens.bgSurface,
                            titleContentColor = tokens.textPrimary,
                        ),
                        navigationIcon = {
                            if (state.viewStack.size > 1) {
                                IconButton(onClick = { viewModel.navigateBackView() }) {
                                    Icon(
                                        Icons.AutoMirrored.Outlined.ArrowBack,
                                        contentDescription = stringResource(R.string.nav_back),
                                    )
                                }
                            }
                        },
                        title = {
                            Text(
                                text = when {
                                    state.showTodaySpace -> if (isChineseLocale) "今日空间" else "Today"
                                    else -> state.activeIsland?.name ?: stringResource(R.string.app_name)
                                },
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                fontWeight = FontWeight.SemiBold,
                            )
                        },
                        // Zero-guesswork top bar: clearly labeled primary action + Import / Share menus + More
                        actions = {
                            TextButton(onClick = { viewModel.openShaper() }) {
                                Icon(
                                    Icons.Outlined.AutoAwesome,
                                    contentDescription = null,
                                    modifier = Modifier.size(18.dp),
                                )
                                Spacer(Modifier.width(4.dp))
                                Text(stringResource(R.string.action_shaper))
                            }

                            Box {
                                TextButton(onClick = { importMenuExpanded = true }) {
                                    Icon(
                                        Icons.Outlined.Download,
                                        contentDescription = null,
                                        modifier = Modifier.size(18.dp),
                                    )
                                    Spacer(Modifier.width(3.dp))
                                    Text(stringResource(R.string.action_import))
                                }
                                DropdownMenu(
                                    expanded = importMenuExpanded,
                                    onDismissRequest = { importMenuExpanded = false },
                                ) {
                                    DropdownMenuItem(
                                        text = { Text(stringResource(R.string.menu_import_island_file)) },
                                        leadingIcon = { Icon(Icons.Outlined.Download, null) },
                                        onClick = {
                                            importMenuExpanded = false
                                            onImportIslandFile()
                                        },
                                    )
                                    DropdownMenuItem(
                                        text = { Text(stringResource(R.string.menu_scan_qr)) },
                                        leadingIcon = { Icon(Icons.Outlined.QrCodeScanner, null) },
                                        onClick = {
                                            importMenuExpanded = false
                                            viewModel.setShowQrScanner(true)
                                        },
                                    )
                                }
                            }

                            if (state.activeIsland != null) {
                                Box {
                                    TextButton(onClick = { shareMenuExpanded = true }) {
                                        Icon(
                                            Icons.Outlined.Share,
                                            contentDescription = null,
                                            modifier = Modifier.size(18.dp),
                                        )
                                        Spacer(Modifier.width(3.dp))
                                        Text(stringResource(R.string.action_share))
                                    }
                                    DropdownMenu(
                                        expanded = shareMenuExpanded,
                                        onDismissRequest = { shareMenuExpanded = false },
                                    ) {
                                        DropdownMenuItem(
                                            text = { Text(stringResource(R.string.menu_export_html_template)) },
                                            onClick = {
                                                shareMenuExpanded = false
                                                onExportHtml(FfiHtmlExportMode.TEMPLATE_SYNTHETIC)
                                            },
                                        )
                                        DropdownMenuItem(
                                            text = { Text(stringResource(R.string.menu_export_html_archive)) },
                                            onClick = {
                                                shareMenuExpanded = false
                                                onExportHtml(FfiHtmlExportMode.FULL_ARCHIVE)
                                            },
                                        )
                                        DropdownMenuItem(
                                            text = { Text(stringResource(R.string.menu_export_package_json)) },
                                            onClick = {
                                                shareMenuExpanded = false
                                                onExportPackageJson()
                                            },
                                        )
                                    }
                                }
                            }

                            Box {
                                IconButton(onClick = { moreMenuExpanded = true }) {
                                    Icon(
                                        Icons.Outlined.MoreVert,
                                        contentDescription = stringResource(R.string.action_more),
                                    )
                                }
                                DropdownMenu(
                                    expanded = moreMenuExpanded,
                                    onDismissRequest = { moreMenuExpanded = false },
                                ) {
                                    DropdownMenuItem(
                                        text = { Text(stringResource(R.string.menu_theme_studio)) },
                                        leadingIcon = { Icon(Icons.Outlined.Palette, null) },
                                        onClick = {
                                            moreMenuExpanded = false
                                            viewModel.setShowThemeSheet(true)
                                        },
                                    )
                                    DropdownMenuItem(
                                        text = { Text(stringResource(R.string.menu_theme_packs)) },
                                        leadingIcon = { Icon(Icons.Outlined.Palette, null) },
                                        onClick = {
                                            moreMenuExpanded = false
                                            viewModel.openThemePackSheet()
                                        },
                                    )
                                    DropdownMenuItem(
                                        text = { Text(stringResource(R.string.menu_data_to_island)) },
                                        leadingIcon = { Icon(Icons.Outlined.Download, null) },
                                        onClick = {
                                            moreMenuExpanded = false
                                            viewModel.setShowDataToIslandSheet(true)
                                        },
                                    )
                                    if (state.activeIsland != null) {
                                        DropdownMenuItem(
                                            text = { Text(stringResource(R.string.menu_markdown_sync)) },
                                            leadingIcon = { Icon(Icons.Outlined.CloudSync, null) },
                                            onClick = {
                                                moreMenuExpanded = false
                                                viewModel.setShowMarkdownSyncSheet(true)
                                            },
                                        )
                                        DropdownMenuItem(
                                            text = { Text(stringResource(R.string.menu_layout_edit)) },
                                            leadingIcon = { Icon(Icons.Outlined.SwapVert, null) },
                                            onClick = {
                                                moreMenuExpanded = false
                                                viewModel.toggleLayoutEditing()
                                            },
                                        )
                                        DropdownMenuItem(
                                            text = { Text(stringResource(R.string.menu_evolution_story)) },
                                            leadingIcon = { Icon(Icons.Outlined.History, null) },
                                            onClick = {
                                                moreMenuExpanded = false
                                                viewModel.openEvolutionSheet()
                                            },
                                        )
                                    }
                                    DropdownMenuItem(
                                        text = {
                                            Text(
                                                "${stringResource(R.string.prefs_sensory_sound_toggle)}: ${
                                                    if (sensoryEngine.isSoundEnabled) {
                                                        if (isChineseLocale) "开" else "On"
                                                    } else {
                                                        if (isChineseLocale) "关" else "Off"
                                                    }
                                                }",
                                            )
                                        },
                                        onClick = {
                                            sensoryEngine.toggleSound()
                                            if (sensoryEngine.isSoundEnabled) {
                                                sensoryEngine.play(HolmSensoryCue.TICK)
                                            }
                                            moreMenuExpanded = false
                                        },
                                    )
                                    DropdownMenuItem(
                                        text = { Text(stringResource(R.string.menu_reminders)) },
                                        leadingIcon = { Icon(Icons.Outlined.Notifications, null) },
                                        onClick = {
                                            moreMenuExpanded = false
                                            viewModel.setShowRemindersSheet(true)
                                        },
                                    )
                                    DropdownMenuItem(
                                        text = {
                                            val badge = state.unreadRoutineCount
                                            Text(
                                                if (isChineseLocale) {
                                                    if (badge > 0) "例行简报 ($badge)" else "例行简报"
                                                } else {
                                                    if (badge > 0) "Briefings ($badge)" else "Briefings"
                                                },
                                            )
                                        },
                                        leadingIcon = { Icon(Icons.Outlined.Inbox, null) },
                                        onClick = {
                                            moreMenuExpanded = false
                                            viewModel.openRoutineInbox()
                                        },
                                    )
                                    state.activeIsland?.let { activeForCover ->
                                        DropdownMenuItem(
                                            text = {
                                                Text(if (isChineseLocale) "生成本地封面" else "Generate cover")
                                            },
                                            leadingIcon = { Icon(Icons.Outlined.Image, null) },
                                            onClick = {
                                                moreMenuExpanded = false
                                                viewModel.generateAndSaveProceduralCover(
                                                    island = activeForCover,
                                                    isDark = systemDark,
                                                    isChinese = isChineseLocale,
                                                )
                                            },
                                        )
                                    }
                                    DropdownMenuItem(
                                        text = { Text(stringResource(R.string.menu_sync_settings)) },
                                        leadingIcon = { Icon(Icons.Outlined.CloudSync, null) },
                                        onClick = {
                                            moreMenuExpanded = false
                                            viewModel.setShowSyncSheet(true)
                                        },
                                    )
                                    DropdownMenuItem(
                                        text = { Text(stringResource(R.string.menu_model_settings)) },
                                        leadingIcon = { Icon(Icons.Outlined.SmartToy, null) },
                                        onClick = {
                                            moreMenuExpanded = false
                                            viewModel.setShowModelSheet(true)
                                        },
                                    )
                                    if (state.activeIsland != null) {
                                        DropdownMenuItem(
                                            text = { Text(stringResource(R.string.menu_time_machine)) },
                                            leadingIcon = { Icon(Icons.Outlined.History, null) },
                                            onClick = {
                                                moreMenuExpanded = false
                                                viewModel.openHistorySheet()
                                            },
                                        )
                                        HorizontalDivider()
                                        DropdownMenuItem(
                                            text = {
                                                Text(
                                                    stringResource(R.string.menu_delete_island),
                                                    color = tokens.danger,
                                                )
                                            },
                                            leadingIcon = { Icon(Icons.Outlined.Delete, null, tint = tokens.danger) },
                                            onClick = {
                                                moreMenuExpanded = false
                                                state.activeIsland?.let { viewModel.requestDeleteIsland(it) }
                                            },
                                        )
                                    }
                                }
                            }
                        },
                    )
                },
            ) { innerPadding ->
                Column(
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(innerPadding),
                ) {
                    if (state.islands.isEmpty()) {
                        // 0-island empty state with one-tap restore seeds
                        EmptyIslandsView(
                            onRestoreSeeds = { viewModel.restoreStarterSeeds(context, seedsRestoredMsg) },
                            onCreateWithShaper = { viewModel.openShaper() },
                            modifier = Modifier.fillMaxSize(),
                        )
                    } else {
                        // Multi-island horizontal strip + quick reorder menu
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 16.dp, vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            LazyRow(
                                modifier = Modifier.weight(1f),
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                item(key = "__today_space__") {
                                    val unread = state.unreadRoutineCount
                                    FilterChip(
                                        selected = state.showTodaySpace,
                                        onClick = { viewModel.setShowTodaySpace(!state.showTodaySpace) },
                                        leadingIcon = {
                                            Icon(
                                                imageVector = Icons.Outlined.Dashboard,
                                                contentDescription = null,
                                                modifier = Modifier.size(16.dp),
                                            )
                                        },
                                        label = {
                                            Text(
                                                text = if (isChineseLocale) {
                                                    if (unread > 0) "今日空间 ($unread)" else "今日空间"
                                                } else {
                                                    if (unread > 0) "Today ($unread)" else "Today"
                                                },
                                                maxLines = 1,
                                            )
                                        },
                                    )
                                }
                                items(state.islands, key = { it.islandId }) { island ->
                                    val selected = !state.showTodaySpace && island.islandId == state.activeIslandId
                                    FilterChip(
                                        selected = selected,
                                        onClick = { viewModel.selectIsland(island.islandId) },
                                        leadingIcon = {
                                            Icon(
                                                imageVector = IconMapper.fromSymbolName(island.icon),
                                                contentDescription = null,
                                                modifier = Modifier.size(16.dp),
                                            )
                                        },
                                        label = {
                                            Text(
                                                "${island.name} (${island.recordCount})",
                                                maxLines = 1,
                                            )
                                        },
                                    )
                                }
                            }
                            if (state.islands.size > 1 && state.activeIslandId != null) {
                                val currentId = state.activeIslandId!!
                                val currentIndex = state.islands.indexOfFirst { it.islandId == currentId }
                                Box {
                                    IconButton(onClick = { reorderMenuExpanded = true }) {
                                        Icon(
                                            Icons.Outlined.SwapVert,
                                            contentDescription = stringResource(R.string.hub_reorder_menu),
                                        )
                                    }
                                    DropdownMenu(
                                        expanded = reorderMenuExpanded,
                                        onDismissRequest = { reorderMenuExpanded = false },
                                    ) {
                                        DropdownMenuItem(
                                            text = { Text(stringResource(R.string.hub_move_to_top)) },
                                            enabled = currentIndex > 0,
                                            onClick = {
                                                reorderMenuExpanded = false
                                                viewModel.moveIslandToTop(currentId)
                                            },
                                        )
                                        DropdownMenuItem(
                                            text = { Text(stringResource(R.string.hub_move_up)) },
                                            enabled = currentIndex > 0,
                                            onClick = {
                                                reorderMenuExpanded = false
                                                viewModel.moveIslandBy(currentId, -1)
                                            },
                                        )
                                        DropdownMenuItem(
                                            text = { Text(stringResource(R.string.hub_move_down)) },
                                            enabled = currentIndex in 0 until state.islands.lastIndex,
                                            onClick = {
                                                reorderMenuExpanded = false
                                                viewModel.moveIslandBy(currentId, 1)
                                            },
                                        )
                                    }
                                }
                            }
                        }

                        // Optional Today Space Bento canvas OR Active island Arena content
                        if (state.showTodaySpace) {
                            val isModelConfiguredToday = remember(state.showModelSheet, state.activeIslandId) {
                                viewModel.engine.keyStore.getLlmConfig().isConfigured
                            }
                            Box(modifier = Modifier.fillMaxSize()) {
                                Column(
                                    modifier = Modifier
                                        .fillMaxSize()
                                        .verticalScroll(rememberScrollState()),
                                ) {
                                    TodaySpaceScreen(
                                        uiState = state.todaySpaceState,
                                        allIslands = state.islands,
                                        onOpenIsland = { id -> viewModel.selectIsland(id) },
                                        onOpenBriefings = { viewModel.openRoutineInbox() },
                                        onTogglePin = { id, pinned -> viewModel.toggleTodaySpacePin(id, pinned) },
                                        onUpdateSpan = { id, span -> viewModel.updateTodaySpaceTileSpan(id, span) },
                                        onCompleteTodo = { todoId -> viewModel.completeTodayTodo(todoId) },
                                        onGenerateCover = { island ->
                                            viewModel.generateAndSaveProceduralCover(
                                                island = island,
                                                isDark = systemDark,
                                                isChinese = isChineseLocale,
                                            )
                                        },
                                        isChinese = isChineseLocale,
                                    )
                                    Spacer(Modifier.height(112.dp))
                                }

                                AgentTalkBar(
                                    session = viewModel.agentSession,
                                    activeIslandName = if (isChineseLocale) "今日空间" else "Today",
                                    isModelConfigured = isModelConfiguredToday,
                                    onOpenModelSettings = { viewModel.setShowModelSheet(true) },
                                    onNavigateToIsland = { targetId -> viewModel.selectIsland(targetId) },
                                    onRequestExportFileTarget = { confirm ->
                                        viewModel.agentSession.dismissConfirmation()
                                        if (confirm.toolName == "export_html") {
                                            val exportMode = if (confirm.exportMode == "full_archive") {
                                                FfiHtmlExportMode.FULL_ARCHIVE
                                            } else {
                                                FfiHtmlExportMode.TEMPLATE_SYNTHETIC
                                            }
                                            onExportHtml(exportMode)
                                        } else {
                                            viewModel.setShowMarkdownSyncSheet(true)
                                        }
                                    },
                                    isChinese = isChineseLocale,
                                    modifier = Modifier
                                        .align(Alignment.BottomCenter)
                                        .navigationBarsPadding(),
                                )
                            }
                        } else {
                        val snap = state.snapshot
                        if (snap != null) {
                            var primaryEntity by remember(snap.islandId) {
                                mutableStateOf<Pair<String, Set<String>>?>(null)
                            }
                            LaunchedEffect(snap.islandId) {
                                primaryEntity = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
                                    runCatching {
                                        viewModel.engine.listIslandSchemaSummary(snap.islandId)
                                            .entities.firstOrNull()?.let { ent ->
                                                ent.entityId to ent.fields.map { it.name }.toSet()
                                            }
                                    }.getOrNull()
                                }
                            }
                            val activeIslandName = state.islands.firstOrNull { it.islandId == snap.islandId }?.name
                            val availableIslandPairs = remember(state.islands) {
                                state.islands.map { it.islandId to it.name }
                            }
                            val isModelConfigured = remember(state.showModelSheet, state.activeIslandId) {
                                viewModel.engine.keyStore.getLlmConfig().isConfigured
                            }
                            val smartFormProvider = remember(snap.islandId, isModelConfigured) {
                                viewModel.buildSmartFormFillProvider(snap.islandId)
                            }
                            val dismissQaInteraction = remember { MutableInteractionSource() }
                            Box(modifier = Modifier.fillMaxSize()) {
                                Column(
                                    modifier = Modifier
                                        .fillMaxSize()
                                        .verticalScroll(rememberScrollState())
                                        .then(
                                            if (agentState.qaCard != null && agentState.qaCard?.isCollapsed == false) {
                                                Modifier.clickable(
                                                    interactionSource = dismissQaInteraction,
                                                    indication = null,
                                                ) { viewModel.agentSession.collapseQaCard() }
                                            } else {
                                                Modifier
                                            },
                                        )
                                        .padding(horizontal = 16.dp, vertical = 10.dp),
                                ) {
                                    if (!isModelConfigured) {
                                        primaryEntity?.let { (entityId, fieldKeys) ->
                                            QuickCaptureBar(
                                                islandId = snap.islandId,
                                                entity = entityId,
                                                engine = viewModel.engine,
                                                islandName = activeIslandName,
                                                fieldKeys = fieldKeys,
                                                availableIslands = availableIslandPairs,
                                                modifier = Modifier.padding(bottom = 10.dp),
                                                onSave = { fields, undoRequest ->
                                                    val formNode = snap.arena.nodes.firstOrNull {
                                                        val k = it.kind
                                                        k is uniffi.holm_ffi.FfiFlatNodeKind.Form && k.entity == entityId
                                                    }
                                                    val submitActionId = (formNode?.kind as? uniffi.holm_ffi.FfiFlatNodeKind.Form)?.submitAction
                                                    if (submitActionId != null) {
                                                        viewModel.executeAction(
                                                            uniffi.holm_ffi.FfiActionBinding(submitActionId, emptyMap(), null),
                                                            fields,
                                                            undoRequest.message,
                                                        )
                                                    } else {
                                                        viewModel.showBanner(undoRequest.message)
                                                    }
                                                },
                                                onSwitchIsland = { targetId ->
                                                    viewModel.selectIsland(targetId)
                                                },
                                                onShape = { instruction ->
                                                    viewModel.openShaper(instruction)
                                                },
                                            )
                                        }
                                    }
                                    DirectLayoutToolbarBar(
                                        isEditing = state.isEditingLayout,
                                        currentLayout = LayoutPageMode.SINGLE_COLUMN,
                                        errorMessage = state.layoutErrorMessage,
                                        isChinese = isChineseLocale,
                                        onAction = { action ->
                                            viewModel.applyLayoutTweakAction(action, isChineseLocale)
                                        },
                                        onDismissError = { viewModel.clearLayoutError() },
                                        modifier = Modifier.padding(bottom = 8.dp),
                                    )
                                    ArenaRenderer(
                                        arena = snap.arena,
                                        callbacks = ArenaCallbacks(
                                            onAction = { binding, draft ->
                                                viewModel.executeAction(binding, draft, savedToast)
                                            },
                                            onStateChange = { key, value ->
                                                viewModel.onStateChange(key, value)
                                            },
                                            onFixInShaper = { suggestedPrompt ->
                                                viewModel.openShaper(suggestedPrompt)
                                            },
                                            thumbnailLoader = { attachmentId ->
                                                viewModel.engine.loadThumbnailBitmap(attachmentId)
                                            },
                                            fullImageLoader = { attachmentId ->
                                                viewModel.engine.loadFullBitmap(attachmentId)
                                            },
                                            onFocusNode = { nodeId, recordId, label ->
                                                viewModel.focusBlockForAgent(nodeId, recordId, label)
                                            },
                                            smartFormFillProvider = smartFormProvider,
                                        ),
                                        serverFieldErrors = state.fieldErrors,
                                    )
                                    // Generous bottom scroll margin so content never hides behind floating pill bar.
                                    Spacer(Modifier.height(112.dp))
                                }

                                AgentTalkBar(
                                    session = viewModel.agentSession,
                                    activeIslandName = activeIslandName,
                                    isModelConfigured = isModelConfigured,
                                    onOpenModelSettings = { viewModel.setShowModelSheet(true) },
                                    onNavigateToIsland = { targetId -> viewModel.selectIsland(targetId) },
                                    onRequestExportFileTarget = { confirm ->
                                        viewModel.agentSession.dismissConfirmation()
                                        if (confirm.toolName == "export_html") {
                                            val exportMode = if (confirm.exportMode == "full_archive") {
                                                FfiHtmlExportMode.FULL_ARCHIVE
                                            } else {
                                                FfiHtmlExportMode.TEMPLATE_SYNTHETIC
                                            }
                                            onExportHtml(exportMode)
                                        } else {
                                            viewModel.setShowMarkdownSyncSheet(true)
                                        }
                                    },
                                    isChinese = isChineseLocale,
                                    modifier = Modifier
                                        .align(Alignment.BottomCenter)
                                        .navigationBarsPadding(),
                                )
                            }
                        }
                        }
                    }
                }
            }

            // --- Confirmation Dialog for Safe Island Deletion ---
            state.deleteTargetIsland?.let { target ->
                AlertDialog(
                    onDismissRequest = { viewModel.dismissDeleteIsland() },
                    title = { Text(stringResource(R.string.hub_delete_title, target.name)) },
                    text = { Text(stringResource(R.string.hub_delete_message)) },
                    dismissButton = {
                        TextButton(onClick = { viewModel.dismissDeleteIsland() }) {
                            Text(stringResource(R.string.action_cancel))
                        }
                    },
                    confirmButton = {
                        Button(onClick = { viewModel.confirmDeleteIsland(context) }) {
                            Text(stringResource(R.string.action_delete))
                        }
                    },
                )
            }

            // --- Import Preview Dialog ---
            state.pendingImport?.let { pending ->
                AlertDialog(
                    onDismissRequest = { viewModel.dismissImportPreview() },
                    title = { Text(stringResource(R.string.import_preview_title)) },
                    text = {
                        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text(
                                "${pending.preview.islandName} (${pending.preview.entityCount} entities, ${pending.preview.viewCount} views)",
                                style = MaterialTheme.typography.bodyLarge,
                            )
                            if (pending.preview.renamedDueToConflict) {
                                Text(
                                    stringResource(R.string.import_conflict_banner, pending.preview.resolvedIslandId),
                                    color = tokens.warning,
                                    style = MaterialTheme.typography.bodyMedium,
                                )
                            }
                        }
                    },
                    dismissButton = {
                        TextButton(onClick = { viewModel.dismissImportPreview() }) {
                            Text(stringResource(R.string.action_cancel))
                        }
                    },
                    confirmButton = {
                        Button(onClick = { viewModel.commitImportPreview(importSuccessFmt) }) {
                            Text(stringResource(R.string.action_confirm))
                        }
                    },
                )
            }

            // --- Sheets ---
            if (state.showThemeSheet) {
                ThemeStudioSheet(
                    currentSpec = state.themeSpec,
                    systemIsDark = systemDark,
                    onPreviewChange = { viewModel.previewTheme(it) },
                    onApply = { viewModel.applyTheme(it) },
                    onDismiss = { viewModel.setShowThemeSheet(false) },
                )
            }

            if (state.showShaperSheet) {
                ShaperSheet(
                    controller = viewModel.shaperController,
                    activeIslandId = state.activeIslandId,
                    initialPrompt = state.shaperInitialPrompt,
                    engine = viewModel.engine,
                    agentPreview = agentState.pendingSandboxPreview,
                    onOpenHistory = {
                        viewModel.closeShaper()
                        viewModel.openHistorySheet()
                    },
                    onNewConversation = {
                        viewModel.startNewAgentConversation()
                    },
                    onOpenModelSettings = {
                        viewModel.closeShaper()
                        viewModel.setShowModelSheet(true)
                    },
                    onConfirmAgentPreview = { previewId ->
                        viewModel.commitAgentSandboxPreview(previewId)
                    },
                    onDiscardAgentPreview = { previewId ->
                        viewModel.discardAgentSandboxPreview(previewId)
                    },
                    onCommitApplied = { id -> viewModel.refreshIslands(id) },
                    onDismiss = { viewModel.closeShaper() },
                    onCommitClick = { viewModel.commitShaperPreview() },
                )
            }

            if (state.showModelSheet) {
                ModelSettingsSheet(
                    currentConfig = viewModel.engine.keyStore.getLlmConfig(),
                    llmClient = viewModel.llmClient,
                    onSave = { cfg -> viewModel.saveLlmConfig(cfg) },
                    onDismiss = { viewModel.setShowModelSheet(false) },
                )
            }

            if (state.showSyncSheet) {
                SyncSettingsSheet(
                    engine = viewModel.engine,
                    coordinator = viewModel.syncCoordinator,
                    onExportBlobClick = onExportSyncBlob,
                    onImportBlobClick = onImportSyncBlob,
                    onSyncCompleted = { viewModel.refreshIslands() },
                    onDismiss = { viewModel.setShowSyncSheet(false) },
                )
            }

            if (state.showRemindersSheet) {
                RemindersSheet(
                    engine = viewModel.engine,
                    keyStore = viewModel.engine.keyStore,
                    onRequestNotificationPermission = onRequestNotificationPermission,
                    onDismiss = { viewModel.setShowRemindersSheet(false) },
                )
            }

            if (state.showRoutineInboxSheet) {
                RoutineInboxSheet(
                    runs = state.routineRuns,
                    routines = state.routines,
                    activeIslandId = state.activeIslandId,
                    activeIslandName = state.activeIsland?.name,
                    onPreviewEdit = { run -> viewModel.previewRoutineRunEdit(run) },
                    onConvertToTodo = { run -> viewModel.convertRoutineRunToTodo(run, isChineseLocale) },
                    onUpdateRunStatus = { runId, status -> viewModel.updateRoutineRunStatus(runId, status) },
                    onPinMiniWidget = { widget -> viewModel.pinMiniWidgetFromInbox(widget) },
                    onUpsertRoutine = { input -> viewModel.upsertRoutine(input, context) },
                    onToggleRoutineEnabled = { id, enabled -> viewModel.toggleRoutineEnabled(id, enabled, context) },
                    onDeleteRoutine = { id -> viewModel.deleteRoutine(id, context) },
                    onDismiss = { viewModel.closeRoutineInbox() },
                    isChinese = isChineseLocale,
                )
            }

            state.pendingTier2CoverRequest?.let { req ->
                val targetIsland = state.islands.firstOrNull { it.islandId == req.islandId }
                Tier2ImageConfirmDialog(
                    request = req,
                    isChinese = isChineseLocale,
                    onConfirmSend = {
                        viewModel.dismissTier2CoverConfirm()
                        viewModel.showBanner(
                            if (isChineseLocale) {
                                "暂未配置云端生图接口，已改用离线封面"
                            } else {
                                "No image endpoint configured; generated offline cover instead"
                            },
                        )
                        targetIsland?.let { island ->
                            viewModel.generateAndSaveProceduralCover(island, systemDark, isChineseLocale)
                        }
                    },
                    onUseOfflineInstead = {
                        viewModel.dismissTier2CoverConfirm()
                        targetIsland?.let { island ->
                            viewModel.generateAndSaveProceduralCover(island, systemDark, isChineseLocale)
                        }
                    },
                    onDismiss = { viewModel.dismissTier2CoverConfirm() },
                )
            }

            if (state.showDataToIslandSheet) {
                DataToIslandSheet(
                    callbacks = DataToIslandSheetCallbacks(
                        preview = { source, themeOverride, primitiveOverride, nameOverride ->
                            val raw = when (source) {
                                is DropDataSourcePayload.Bytes -> {
                                    val fmt = when (source.format) {
                                        DropDataFormatOption.AUTO -> FfiDropDataFormat.AUTO
                                        DropDataFormatOption.CSV -> FfiDropDataFormat.CSV
                                        DropDataFormatOption.TSV -> FfiDropDataFormat.TSV
                                        DropDataFormatOption.JSON_ARRAY -> FfiDropDataFormat.JSON_ARRAY
                                        DropDataFormatOption.MARKDOWN_FOLDER -> FfiDropDataFormat.MARKDOWN_FOLDER
                                    }
                                    viewModel.engine.previewDataToIslandWithRows(
                                        rawBytes = source.data,
                                        format = fmt,
                                        titleHint = source.titleHint,
                                        themeOverride = themeOverride,
                                        primitiveOverride = primitiveOverride,
                                        islandNameOverride = nameOverride,
                                    )
                                }
                                is DropDataSourcePayload.MarkdownFolder -> {
                                    viewModel.engine.previewMarkdownFolderToIsland(
                                        folderPath = source.path,
                                        themeOverride = themeOverride,
                                        primitiveOverride = primitiveOverride,
                                        islandNameOverride = nameOverride,
                                    )
                                }
                            }
                            DropDataPreviewUi(
                                detectedFormat = when (raw.detectedFormat) {
                                    FfiDropDataFormat.AUTO -> DropDataFormatOption.AUTO
                                    FfiDropDataFormat.CSV -> DropDataFormatOption.CSV
                                    FfiDropDataFormat.TSV -> DropDataFormatOption.TSV
                                    FfiDropDataFormat.JSON_ARRAY -> DropDataFormatOption.JSON_ARRAY
                                    FfiDropDataFormat.MARKDOWN_FOLDER -> DropDataFormatOption.MARKDOWN_FOLDER
                                },
                                suggestedName = raw.suggestedName,
                                suggestedTheme = raw.suggestedTheme,
                                suggestedPrimitive = raw.suggestedPrimitive,
                                rowCount = raw.rowCount.toInt(),
                                columnHeaders = raw.columnHeaders,
                                fields = raw.fields.map {
                                    DropInferredFieldUi(
                                        fieldName = it.fieldName,
                                        displayLabel = it.displayLabel,
                                        fieldTypeLabel = it.fieldType.name.lowercase(),
                                        sampleValues = it.sampleValues,
                                    )
                                },
                                previewRows = raw.previewRows.map {
                                    DropPreviewRowUi(rowIndex = it.rowIndex.toInt(), displayCells = it.displayCells)
                                },
                                warnings = raw.warnings,
                            )
                        },
                        commit = { source, themeOverride, primitiveOverride, nameOverride ->
                            val raw = when (source) {
                                is DropDataSourcePayload.Bytes -> {
                                    val fmt = when (source.format) {
                                        DropDataFormatOption.AUTO -> FfiDropDataFormat.AUTO
                                        DropDataFormatOption.CSV -> FfiDropDataFormat.CSV
                                        DropDataFormatOption.TSV -> FfiDropDataFormat.TSV
                                        DropDataFormatOption.JSON_ARRAY -> FfiDropDataFormat.JSON_ARRAY
                                        DropDataFormatOption.MARKDOWN_FOLDER -> FfiDropDataFormat.MARKDOWN_FOLDER
                                    }
                                    viewModel.engine.createIslandFromData(
                                        rawBytes = source.data,
                                        format = fmt,
                                        titleHint = source.titleHint,
                                        themeOverride = themeOverride,
                                        primitiveOverride = primitiveOverride,
                                        islandNameOverride = nameOverride,
                                    )
                                }
                                is DropDataSourcePayload.MarkdownFolder -> {
                                    viewModel.engine.createIslandFromMarkdownFolder(
                                        folderPath = source.path,
                                        themeOverride = themeOverride,
                                        primitiveOverride = primitiveOverride,
                                        islandNameOverride = nameOverride,
                                    )
                                }
                            }
                            DropDataCommitResultUi(
                                islandId = raw.islandId,
                                islandName = raw.islandName,
                                insertedCount = raw.insertedCount.toInt(),
                                warnings = raw.warnings,
                            )
                        },
                    ),
                    onPickFile = onImportIslandFile,
                    onPickFolder = onImportIslandFile,
                    onCreated = { outcome ->
                        viewModel.setShowDataToIslandSheet(false)
                        viewModel.refreshIslands(selectIslandId = outcome.islandId)
                    },
                    onDismiss = { viewModel.setShowDataToIslandSheet(false) },
                )
            }

            if (state.showMarkdownSyncSheet) {
                val active = state.activeIsland
                if (active != null) {
                    val entity = state.snapshot?.arena?.nodes
                        ?.firstNotNullOfOrNull { (it.kind as? uniffi.holm_ffi.FfiFlatNodeKind.Form)?.entity }
                        ?: "entries"
                    MarkdownSyncSheet(
                        islandName = active.name,
                        selectedFolderPath = null,
                        callbacks = MarkdownSyncSheetCallbacks(
                            exportFolder = { path ->
                                val r = viewModel.engine.exportIslandToMarkdownFolder(active.islandId, entity, path)
                                MarkdownSyncReportUi(
                                    exportedCount = r.exportedCount.toInt(),
                                    importedCount = r.importedCount.toInt(),
                                    updatedCount = r.updatedCount.toInt(),
                                    skippedCount = r.skippedCount.toInt(),
                                    conflictPaths = r.conflictPaths,
                                    warnings = r.warnings,
                                )
                            },
                            syncFolder = { path, policy ->
                                val ffiPolicy = when (policy) {
                                    MarkdownConflictChoiceUi.PREFER_FILE -> FfiMarkdownConflictPolicy.PREFER_FILE
                                    MarkdownConflictChoiceUi.PREFER_HOLM -> FfiMarkdownConflictPolicy.PREFER_HOLM
                                    MarkdownConflictChoiceUi.SKIP -> FfiMarkdownConflictPolicy.SKIP
                                }
                                val r = viewModel.engine.syncIslandWithMarkdownFolder(active.islandId, entity, path, ffiPolicy)
                                MarkdownSyncReportUi(
                                    exportedCount = r.exportedCount.toInt(),
                                    importedCount = r.importedCount.toInt(),
                                    updatedCount = r.updatedCount.toInt(),
                                    skippedCount = r.skippedCount.toInt(),
                                    conflictPaths = r.conflictPaths,
                                    warnings = r.warnings,
                                )
                            },
                        ),
                        onPickFolder = onImportIslandFile,
                        onSynced = { viewModel.refreshIslands(selectIslandId = active.islandId) },
                        onDismiss = { viewModel.setShowMarkdownSyncSheet(false) },
                    )
                }
            }

            if (state.showEvolutionSheet) {
                val active = state.activeIsland
                if (active != null) {
                    EvolutionStorySheet(
                        islandName = active.name,
                        frames = state.evolutionFrames,
                        isChinese = isChineseLocale,
                        errorMessage = state.evolutionErrorMessage,
                        onForkRevision = { revId, newName, copyRecords ->
                            viewModel.forkIslandFromEvolution(revId, newName, copyRecords)
                        },
                        onDismiss = { viewModel.closeEvolutionSheet() },
                    )
                }
            }

            if (state.showThemePackSheet) {
                ThemePackSheet(
                    packs = state.themePacks,
                    isChinese = isChineseLocale,
                    onValidatePack = { raw -> viewModel.engine.validateThemePackJson(raw) },
                    onImportPack = { raw, nowMs ->
                        runCatching { viewModel.engine.importThemePack(raw, nowMs) }
                            .onSuccess { viewModel.refreshThemePacks() }
                    },
                    onDeletePack = { packId -> viewModel.deleteThemePackById(packId) },
                    onApplyPack = { packId -> viewModel.applyThemePackById(packId) },
                    onClearAppliedPack = if (state.activeIslandId != null) {
                        { viewModel.clearAppliedThemePack() }
                    } else {
                        null
                    },
                    onDismiss = { viewModel.closeThemePackSheet() },
                )
            }

            state.pendingBlueprintClone?.let { pending ->
                AlertDialog(
                    onDismissRequest = { viewModel.dismissBlueprintClone() },
                    title = { Text(pending.preview.islandName) },
                    text = {
                        Text(
                            buildString {
                                append("ID: ${pending.preview.resolvedIslandId}")
                                if (pending.preview.renamedDueToConflict) {
                                    append(" (renamed)")
                                }
                                append("\nEntities: ${pending.preview.entityCount} · Views: ${pending.preview.viewCount} · Reminders: ${pending.preview.reminderCount}")
                                append("\nSanitized blueprint: 0 personal records, all write grants stripped.")
                            },
                        )
                    },
                    dismissButton = {
                        TextButton(onClick = { viewModel.dismissBlueprintClone() }) {
                            Text(stringResource(R.string.action_cancel))
                        }
                    },
                    confirmButton = {
                        Button(
                            onClick = { viewModel.commitBlueprintClone() },
                            enabled = pending.preview.diagnostics.isEmpty(),
                        ) {
                            Text(stringResource(R.string.action_confirm))
                        }
                    },
                )
            }

            state.pendingCrossIslandGrant?.let { grant ->
                AlertDialog(
                    onDismissRequest = { viewModel.dismissPendingCrossIslandGrant() },
                    title = { Text("${grant.sourceIslandId} → ${grant.targetIslandId}") },
                    text = { Text(grant.message) },
                    dismissButton = {
                        TextButton(onClick = { viewModel.dismissPendingCrossIslandGrant() }) {
                            Text(stringResource(R.string.action_cancel))
                        }
                    },
                    confirmButton = {
                        Button(onClick = { viewModel.allowPendingCrossIslandGrant() }) {
                            Text(stringResource(R.string.action_confirm))
                        }
                    },
                )
            }

            if (state.showQrScanner) {
                QrScannerSheet(
                    hasCameraPermission = hasCameraPermission,
                    onRequestPermission = onRequestCameraPermission,
                    onCodeScanned = { code ->
                        viewModel.setShowQrScanner(false)
                        viewModel.handleIncomingLink(code)
                    },
                    onDismiss = { viewModel.setShowQrScanner(false) },
                )
            }

            if (state.showHistorySheet) {
                val fmt = remember { SimpleDateFormat("yyyy-MM-dd HH:mm", Locale.getDefault()) }
                ModalBottomSheet(onDismissRequest = { viewModel.closeHistorySheet() }) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 20.dp)
                            .padding(bottom = 28.dp),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Text(stringResource(R.string.history_title), style = MaterialTheme.typography.titleLarge)
                        LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            items(state.revisions, key = { it.revId }) { rev ->
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .clip(RoundedCornerShape(tokens.cornerRadius))
                                        .background(tokens.bgCard)
                                        .border(1.dp, tokens.border, RoundedCornerShape(tokens.cornerRadius))
                                        .padding(12.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                ) {
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text(rev.summary, fontWeight = FontWeight.Medium)
                                        Text(
                                            fmt.format(Date(rev.createdAt)),
                                            style = MaterialTheme.typography.labelSmall,
                                            color = tokens.textSecondary,
                                        )
                                    }
                                    TextButton(
                                        onClick = {
                                            viewModel.rollbackTo(
                                                rev.revId,
                                                String.format(rolledBackFmt, rev.revId.take(8)),
                                            )
                                        },
                                    ) {
                                        Text(stringResource(R.string.history_rollback))
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun EmptyIslandsView(
    onRestoreSeeds: () -> Unit,
    onCreateWithShaper: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    Column(
        modifier = modifier.padding(28.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Box(
            modifier = Modifier
                .size(64.dp)
                .clip(CircleShape)
                .background(theme.accent.copy(alpha = 0.14f)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = Icons.Outlined.AutoAwesome,
                contentDescription = null,
                tint = theme.accent,
                modifier = Modifier.size(30.dp),
            )
        }
        Spacer(Modifier.height(16.dp))
        Text(
            text = stringResource(R.string.hub_empty_title),
            style = MaterialTheme.typography.headlineMedium,
            color = theme.textPrimary,
        )
        Spacer(Modifier.height(8.dp))
        Text(
            text = stringResource(R.string.hub_empty_subtitle),
            style = MaterialTheme.typography.bodyMedium,
            color = theme.textSecondary,
        )
        Spacer(Modifier.height(24.dp))
        Button(onClick = onRestoreSeeds, modifier = Modifier.fillMaxWidth()) {
            Text(stringResource(R.string.hub_restore_seeds))
        }
        Spacer(Modifier.height(10.dp))
        OutlinedButton(onClick = onCreateWithShaper, modifier = Modifier.fillMaxWidth()) {
            Text(stringResource(R.string.hub_new_island))
        }
    }
}
