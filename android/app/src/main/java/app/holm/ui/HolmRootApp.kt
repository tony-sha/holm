package app.holm.ui

import androidx.compose.foundation.Canvas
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
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.CloudSync
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.Dashboard
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Download
import androidx.compose.material.icons.outlined.EventRepeat
import androidx.compose.material.icons.outlined.History
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.KeyboardArrowDown
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material.icons.outlined.Notifications
import androidx.compose.material.icons.outlined.Palette
import androidx.compose.material.icons.outlined.QrCodeScanner
import androidx.compose.material.icons.outlined.Share
import androidx.compose.material.icons.outlined.SmartToy
import androidx.compose.material.icons.outlined.SwapVert
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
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
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.holm.R
import app.holm.agent.AgentTalkBar
import app.holm.agent.RoutineInboxSheet
import app.holm.agent.dismissKeyboardOnOutsideTap
import app.holm.agent.rememberDismissKeyboardOnScrollConnection
import app.holm.core.SeedLocalizationOverlay
import app.holm.media.Tier2ImageConfirmDialog
import app.holm.modelhub.ModelSettingsSheet
import app.holm.primitives.ArenaCallbacks
import app.holm.primitives.ArenaRenderer
import app.holm.primitives.IconMapper
import app.holm.primitives.PrimaryFormResolver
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
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import uniffi.holm_ffi.FfiDropDataFormat
import uniffi.holm_ffi.FfiHolmValue
import uniffi.holm_ffi.FfiHtmlExportMode
import uniffi.holm_ffi.FfiIslandSummary
import uniffi.holm_ffi.FfiMarkdownConflictPolicy
import uniffi.holm_ffi.FfiRevisionInfo
import java.util.Locale

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HolmRootApp(
    viewModel: HolmViewModel,
    hasCameraPermission: Boolean,
    onRequestCameraPermission: () -> Unit,
    onRequestNotificationPermission: () -> Unit,
    onImportIslandFile: () -> Unit,
    onPickDataFile: () -> Unit,
    onPickDataFolder: () -> Unit,
    onExportHtml: (FfiHtmlExportMode) -> Unit,
    onExportPackageJson: () -> Unit,
    onExportSyncBlob: (includeGlobalPrefsV2: Boolean) -> Unit,
    onImportSyncBlob: () -> Unit,
) {
    val state by viewModel.state.collectAsState()
    val agentState by viewModel.agentSession.state.collectAsState()
    // Item113 E-DELETE-01: generic declarative confirm dialog (e.g. delete this choice).
    val pendingArenaAction by viewModel.pendingArenaAction.collectAsState()
    val context = LocalContext.current
    val rootFocusManager = LocalFocusManager.current
    val rootKeyboardController = LocalSoftwareKeyboardController.current
    val rootScrollDismissConnection = rememberDismissKeyboardOnScrollConnection(
        rootFocusManager,
        rootKeyboardController,
    )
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
    var showIslandSwitcher by remember { mutableStateOf(false) }
    // Item111 I-HISTORY-COPY-01: explicit rollback confirmation, parity with Apple.
    var rollbackCandidate by remember { mutableStateOf<FfiRevisionInfo?>(null) }

    val isChineseLocale = remember { Locale.getDefault().language.startsWith("zh") }
    val localizedIslands = remember(state.islands, isChineseLocale) {
        state.islands.map { SeedLocalizationOverlay.localizedSummary(it, isEnglish = !isChineseLocale) }
    }
    val localizedActiveIsland = remember(localizedIslands, state.activeIslandId) {
        localizedIslands.firstOrNull { it.islandId == state.activeIslandId }
    }
    val coroutineScope = rememberCoroutineScope()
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
                            if (state.viewStack.size > 1 && !state.isActiveRouteSheet) {
                                IconButton(
                                    onClick = { viewModel.navigateBackView() },
                                    modifier = Modifier.sizeIn(minWidth = 48.dp, minHeight = 48.dp),
                                ) {
                                    Icon(
                                        Icons.AutoMirrored.Outlined.ArrowBack,
                                        contentDescription = stringResource(R.string.nav_back),
                                    )
                                }
                            }
                        },
                        title = {
                            val titleText = when {
                                state.showTodaySpace -> if (isChineseLocale) "今天" else "Today"
                                else -> localizedActiveIsland?.name ?: stringResource(R.string.app_name)
                            }
                            if (state.islands.isEmpty()) {
                                Text(
                                    text = titleText,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    fontWeight = FontWeight.SemiBold,
                                    modifier = Modifier.semantics { heading() },
                                )
                            } else {
                                Row(
                                    modifier = Modifier
                                        .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                                        .clip(RoundedCornerShape(10.dp))
                                        .clickable { showIslandSwitcher = true }
                                        .padding(horizontal = 6.dp, vertical = 4.dp)
                                        .semantics {
                                            heading()
                                            contentDescription = if (isChineseLocale) {
                                                "切换小岛，当前：$titleText"
                                            } else {
                                                "Switch island, current: $titleText"
                                            }
                                            stateDescription = if (showIslandSwitcher) {
                                                if (isChineseLocale) "小岛列表已展开" else "Island switcher open"
                                            } else {
                                                if (isChineseLocale) "点按换岛" else "Tap to switch"
                                            }
                                        },
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    if (state.showTodaySpace) {
                                        Icon(
                                            imageVector = Icons.Outlined.Dashboard,
                                            contentDescription = null,
                                            tint = tokens.accent,
                                            modifier = Modifier.size(18.dp),
                                        )
                                    } else {
                                        localizedActiveIsland?.let { active ->
                                            Icon(
                                                imageVector = IconMapper.fromSymbolName(active.icon),
                                                contentDescription = null,
                                                tint = tokens.accent,
                                                modifier = Modifier.size(18.dp),
                                            )
                                        }
                                    }
                                    Text(
                                        text = titleText,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                        fontWeight = FontWeight.SemiBold,
                                        modifier = Modifier.weight(1f, fill = false),
                                    )
                                    Icon(
                                        imageVector = Icons.Outlined.KeyboardArrowDown,
                                        contentDescription = null,
                                        tint = tokens.textSecondary,
                                        modifier = Modifier.size(18.dp),
                                    )
                                    if (state.unreadRoutineCount > 0) {
                                        Box(
                                            modifier = Modifier
                                                .size(7.dp)
                                                .clip(CircleShape)
                                                .background(tokens.accent),
                                        )
                                    }
                                }
                            }
                        },
                        // Zero-guesswork top bar: clearly labeled primary action + Import / Share menus + More
                        actions = {
                            TextButton(
                                onClick = { viewModel.openShaper() },
                                modifier = Modifier
                                    .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                                    .semantics {
                                        contentDescription = if (isChineseLocale) "打开塑形器" else "Open Shaper"
                                    },
                            ) {
                                Icon(
                                    Icons.Outlined.AutoAwesome,
                                    contentDescription = null,
                                    modifier = Modifier.size(18.dp),
                                )
                                Spacer(Modifier.width(4.dp))
                                Text(stringResource(R.string.action_shaper))
                            }

                            Box {
                                TextButton(
                                    onClick = { importMenuExpanded = true },
                                    modifier = Modifier
                                        .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                                        .semantics {
                                            contentDescription = if (isChineseLocale) "导入小岛" else "Import island"
                                            stateDescription = if (importMenuExpanded) {
                                                if (isChineseLocale) "菜单已展开" else "Menu open"
                                            } else {
                                                if (isChineseLocale) "菜单已收起" else "Menu closed"
                                            }
                                        },
                                ) {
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
                                    TextButton(
                                        onClick = { shareMenuExpanded = true },
                                        modifier = Modifier
                                            .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                                            .semantics {
                                                contentDescription = if (isChineseLocale) "分享或导出小岛" else "Share or export island"
                                                stateDescription = if (shareMenuExpanded) {
                                                    if (isChineseLocale) "菜单已展开" else "Menu open"
                                                } else {
                                                    if (isChineseLocale) "菜单已收起" else "Menu closed"
                                                }
                                            },
                                    ) {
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
                                IconButton(
                                    onClick = { moreMenuExpanded = true },
                                    modifier = Modifier
                                        .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                                        .semantics {
                                            stateDescription = if (moreMenuExpanded) {
                                                if (isChineseLocale) "菜单已展开" else "Menu open"
                                            } else {
                                                if (isChineseLocale) "菜单已收起" else "Menu closed"
                                            }
                                        },
                                ) {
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
                                                    if (badge > 0) "自动任务 ($badge)" else "自动任务"
                                                } else {
                                                    if (badge > 0) "Routines ($badge)" else "Routines"
                                                },
                                            )
                                        },
                                        leadingIcon = { Icon(Icons.Outlined.EventRepeat, null) },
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
                    val liveStatus = agentState.statusLabel?.takeIf { agentState.isRunning && it.isNotBlank() }
                    if (liveStatus != null) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .background(tokens.bgCard)
                                .padding(horizontal = 16.dp, vertical = 6.dp)
                                .semantics { contentDescription = liveStatus },
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(14.dp),
                                strokeWidth = 2.dp,
                                color = tokens.accent,
                            )
                            Text(
                                text = liveStatus,
                                style = MaterialTheme.typography.labelMedium,
                                color = tokens.textPrimary,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                    if (state.islands.isEmpty()) {
                        // 0-island empty state with one-tap restore seeds
                        EmptyIslandsView(
                            onRestoreSeeds = { viewModel.restoreStarterSeeds(context, seedsRestoredMsg) },
                            onCreateWithShaper = { viewModel.openShaper() },
                            modifier = Modifier.fillMaxSize(),
                        )
                    } else {
                        // Mobile first screen opens directly into the active island (or Today Space
                        // when explicitly chosen from the top-bar Island Switcher).
                        if (state.showTodaySpace) {
                            val isModelConfiguredToday = remember(state.showModelSheet, state.activeIslandId) {
                                viewModel.engine.keyStore.getLlmConfig().isConfigured
                            }
                            Box(modifier = Modifier.fillMaxSize()) {
                                Column(
                                    modifier = Modifier
                                        .fillMaxSize()
                                        .dismissKeyboardOnOutsideTap(rootFocusManager, rootKeyboardController)
                                        .nestedScroll(rootScrollDismissConnection)
                                        .verticalScroll(rememberScrollState()),
                                ) {
                                    TodaySpaceScreen(
                                        uiState = state.todaySpaceState,
                                        allIslands = localizedIslands,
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
                                    // Item103: keep the scroll placeholder aligned with
                                    // the bottom bar; both disappear while the Shaper
                                    // sheet owns its own input.
                                    if (TalkBarVisibilityPolicy.shouldShowBottomTalkBar(state.showShaperSheet)) {
                                        Spacer(Modifier.height(112.dp))
                                    }
                                }

                                // Item103: the Shaper sheet hosts its own input bound to
                                // the same agent session; hide the duplicate bottom bar.
                                if (TalkBarVisibilityPolicy.shouldShowBottomTalkBar(state.showShaperSheet)) {
                                    AgentTalkBar(
                                        session = viewModel.agentSession,
                                        islandId = null,
                                        activeIslandName = if (isChineseLocale) "今天" else "Today",
                                        onManageHabits = { viewModel.openShaperMemoryManager() },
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
                                        onNavigateToRecord = { islandId, recordId ->
                                            viewModel.navigateToRecord(islandId, recordId)
                                        },
                                        onPinIslandToTodaySpace = { islandId ->
                                            viewModel.pinIslandToTodaySpace(islandId)
                                        },
                                        reasoningCapability = state.activeReasoningCapability,
                                        currentReasoningEffort = state.activeReasoningEffort,
                                        onSelectReasoningEffort = { effort ->
                                            viewModel.selectActiveReasoningEffort(effort)
                                        },
                                        modifier = Modifier
                                            .align(Alignment.BottomCenter)
                                            .navigationBarsPadding(),
                                    )
                                }
                            }
                        } else {
                        val rawSnap = state.snapshot
                        val isSheetRoute = state.isActiveRouteSheet && rawSnap != null
                        val snap = if (isSheetRoute && state.backgroundSnapshot != null) {
                            state.backgroundSnapshot
                        } else {
                            rawSnap
                        }
                        if (snap != null) {
                            val localizedArena = remember(snap, isChineseLocale) {
                                SeedLocalizationOverlay.localizedArena(
                                    arena = snap.arena,
                                    islandId = snap.islandId,
                                    isEnglish = !isChineseLocale,
                                )
                            }
                            val mainViewId = if (isSheetRoute) {
                                state.viewStack.dropLast(1).lastOrNull()?.viewId ?: "home"
                            } else {
                                state.activeRoute.viewId
                            }
                            val islandDraftStore = remember(snap.islandId) {
                                viewModel.draftStoreFor(snap.islandId)
                            }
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
                            val activeIslandName = localizedActiveIsland?.name
                            val availableIslandPairs = remember(localizedIslands) {
                                localizedIslands.map { it.islandId to it.name }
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
                                        .dismissKeyboardOnOutsideTap(rootFocusManager, rootKeyboardController)
                                        .nestedScroll(rootScrollDismissConnection)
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
                                    if (snap.islandId == "user_manual") {
                                        val chapterKey = (state.viewState["chapter_filter"] as? FfiHolmValue.Text)?.value
                                            ?: (state.viewState["chapter"] as? FfiHolmValue.Text)?.value
                                        KyotoSealHeaderStrip(
                                            chapterKey = chapterKey,
                                            isChinese = isChineseLocale,
                                            modifier = Modifier.padding(bottom = 10.dp),
                                        )
                                    }
                                    if (snap.islandId in IslandExportHelper.QUICK_EXPORT_ISLAND_IDS) {
                                        QuickExportCardBar(
                                            islandId = snap.islandId,
                                            isChinese = isChineseLocale,
                                            onCopyPlainText = {
                                                val text = IslandExportHelper.buildPlainTextSummary(
                                                    islandName = activeIslandName ?: snap.islandId,
                                                    arena = localizedArena,
                                                    isChinese = isChineseLocale,
                                                )
                                                val ok = IslandExportHelper.copyToClipboard(
                                                    context = context,
                                                    label = activeIslandName ?: "Holm",
                                                    text = text,
                                                )
                                                viewModel.showBanner(
                                                    if (ok) {
                                                        if (isChineseLocale) "已复制纯文本卡片" else "Plain-text card copied"
                                                    } else {
                                                        if (isChineseLocale) "复制失败" else "Copy failed"
                                                    },
                                                )
                                            },
                                            onExportHtmlClick = {
                                                onExportHtml(FfiHtmlExportMode.FULL_ARCHIVE)
                                            },
                                            onSystemShareClick = {
                                                coroutineScope.launch {
                                                    val title = activeIslandName ?: snap.islandId
                                                    val exported = viewModel.buildExportHtml(
                                                        context = context,
                                                        mode = FfiHtmlExportMode.FULL_ARCHIVE,
                                                    )
                                                    val shared = if (exported != null) {
                                                        IslandExportHelper.shareHtmlFile(
                                                            context = context,
                                                            fileName = exported.first,
                                                            htmlContent = exported.second,
                                                            chooserTitle = title,
                                                        )
                                                    } else {
                                                        false
                                                    }
                                                    if (!shared) {
                                                        val fallbackText = IslandExportHelper.buildPlainTextSummary(
                                                            islandName = title,
                                                            arena = localizedArena,
                                                            isChinese = isChineseLocale,
                                                        )
                                                        IslandExportHelper.sharePlainText(context, title, fallbackText)
                                                    }
                                                }
                                            },
                                            modifier = Modifier.padding(bottom = 10.dp),
                                        )
                                    }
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
                                                    val resolvedForm = PrimaryFormResolver.resolveQuickCaptureForm(
                                                        arena = snap.arena,
                                                        targetEntityId = entityId,
                                                    )
                                                    val submitActionId = resolvedForm?.submitAction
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
                                        currentLayout = DirectLayoutPageSync.pageMode(localizedArena),
                                        layoutExplicit = DirectLayoutPageSync.layoutExplicit(localizedArena),
                                        errorMessage = state.layoutErrorMessage,
                                        isChinese = isChineseLocale,
                                        onAction = { action ->
                                            viewModel.applyLayoutTweakAction(action, isChineseLocale)
                                        },
                                        onDismissError = { viewModel.clearLayoutError() },
                                        onCancel = { viewModel.exitLayoutEditing() },
                                        modifier = Modifier.padding(bottom = 8.dp),
                                    )
                                    ArenaRenderer(
                                        arena = localizedArena,
                                        callbacks = ArenaCallbacks(
                                            onAction = { binding, draft ->
                                                // Item113 E-DELETE-01: route through the
                                                // declarative confirm gate so confirm specs
                                                // (delete_decision) present a dialog first.
                                                viewModel.requestArenaAction(binding, draft, savedToast)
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
                                            islandId = snap.islandId,
                                            onDecisionFollowupSelected = { days ->
                                                viewModel.stageDecisionFollowupDays(days)
                                            },
                                            onFormSubmit = { binding, draft, meta ->
                                                viewModel.requestArenaAction(binding, draft, savedToast, meta)
                                            },
                                            onReorderRecords = { entity, sortField, orderedIds, onRollback ->
                                                viewModel.reorderRecords(
                                                    islandId = snap.islandId,
                                                    entity = entity,
                                                    sortField = sortField,
                                                    orderedRecordIds = orderedIds,
                                                    onFailureRollback = onRollback,
                                                )
                                            },
                                            draftStore = islandDraftStore,
                                            activeViewId = mainViewId,
                                            activeViewState = state.viewState,
                                            lastErrorFormNodeId = if (isSheetRoute) null else state.lastSubmittedFormNodeId,
                                        ),
                                        serverFieldErrors = if (isSheetRoute) emptyMap() else state.fieldErrors,
                                        isEditingLayout = state.isEditingLayout,
                                        isChinese = isChineseLocale,
                                        onLayoutAction = { action ->
                                            viewModel.applyLayoutTweakAction(action, isChineseLocale)
                                        },
                                        onLayoutGuardError = { message ->
                                            viewModel.showLayoutError(message)
                                        },
                                    )
                                    // Generous bottom scroll margin so content never hides behind floating pill bar.
                                    // Item103: placeholder is hidden together with the
                                    // bottom bar while the Shaper sheet is open.
                                    if (!isSheetRoute && TalkBarVisibilityPolicy.shouldShowBottomTalkBar(state.showShaperSheet)) {
                                        Spacer(Modifier.height(112.dp))
                                    }
                                }

                                // Item103: hide the duplicate bottom input while the
                                // Shaper sheet's own input or a form sheet is open.
                                if (!isSheetRoute && TalkBarVisibilityPolicy.shouldShowBottomTalkBar(state.showShaperSheet)) {
                                    AgentTalkBar(
                                        session = viewModel.agentSession,
                                        islandId = state.activeIslandId,
                                        activeIslandName = activeIslandName,
                                        onManageHabits = { viewModel.openShaperMemoryManager() },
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
                                        onNavigateToRecord = { islandId, recordId ->
                                            viewModel.navigateToRecord(islandId, recordId)
                                        },
                                        onPinIslandToTodaySpace = { islandId ->
                                            viewModel.pinIslandToTodaySpace(islandId)
                                        },
                                        reasoningCapability = state.activeReasoningCapability,
                                        currentReasoningEffort = state.activeReasoningEffort,
                                        onSelectReasoningEffort = { effort ->
                                            viewModel.selectActiveReasoningEffort(effort)
                                        },
                                        modifier = Modifier
                                            .align(Alignment.BottomCenter)
                                            .navigationBarsPadding(),
                                    )
                                }
                            }

                            // A10.5: PresentationMode.SHEET route modal presentation with explicit
                            // close/cancel header bar and IME keyboard avoidance (`imePadding`).
                            if (isSheetRoute) {
                                val sheetSnap = rawSnap!!
                                val localizedSheetArena = remember(sheetSnap, isChineseLocale) {
                                    SeedLocalizationOverlay.localizedArena(
                                        arena = sheetSnap.arena,
                                        islandId = sheetSnap.islandId,
                                        isEnglish = !isChineseLocale,
                                    )
                                }
                                val sheetRootKind = localizedSheetArena.nodes
                                    .getOrNull(localizedSheetArena.rootIndex.toInt())?.kind
                                val sheetTitle = (sheetRootKind as? uniffi.holm_ffi.FfiFlatNodeKind.Page)?.title
                                    ?.takeIf { it.isNotBlank() }
                                    ?: (localizedActiveIsland?.name ?: stringResource(R.string.app_name))
                                val routeSheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
                                ModalBottomSheet(
                                    onDismissRequest = { viewModel.navigateBackView() },
                                    sheetState = routeSheetState,
                                    containerColor = tokens.bgSurface,
                                    contentColor = tokens.textPrimary,
                                ) {
                                    Column(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .imePadding()
                                            .navigationBarsPadding(),
                                    ) {
                                        Row(
                                            modifier = Modifier
                                                .fillMaxWidth()
                                                .padding(horizontal = 16.dp, vertical = 6.dp),
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.SpaceBetween,
                                        ) {
                                            Text(
                                                text = sheetTitle,
                                                style = MaterialTheme.typography.titleMedium.copy(
                                                    fontWeight = FontWeight.SemiBold,
                                                ),
                                                color = tokens.textPrimary,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                                modifier = Modifier.weight(1f),
                                            )
                                            Row(
                                                verticalAlignment = Alignment.CenterVertically,
                                                horizontalArrangement = Arrangement.spacedBy(4.dp),
                                            ) {
                                                TextButton(
                                                    onClick = { viewModel.navigateBackView() },
                                                ) {
                                                    Text(stringResource(R.string.action_cancel))
                                                }
                                                IconButton(
                                                    onClick = { viewModel.navigateBackView() },
                                                    modifier = Modifier.sizeIn(minWidth = 44.dp, minHeight = 44.dp),
                                                ) {
                                                    Icon(
                                                        imageVector = Icons.Rounded.Close,
                                                        contentDescription = stringResource(R.string.action_close),
                                                        tint = tokens.textSecondary,
                                                    )
                                                }
                                            }
                                        }
                                        HorizontalDivider(color = tokens.border)
                                        Column(
                                            modifier = Modifier
                                                .fillMaxWidth()
                                                .verticalScroll(rememberScrollState())
                                                .padding(horizontal = 16.dp, vertical = 12.dp),
                                        ) {
                                            ArenaRenderer(
                                                arena = localizedSheetArena,
                                                callbacks = ArenaCallbacks(
                                                    onAction = { binding, draft ->
                                                        viewModel.requestArenaAction(binding, draft, savedToast)
                                                    },
                                                    onStateChange = { key, value ->
                                                        viewModel.onStateChange(key, value)
                                                    },
                                                    onFixInShaper = { suggestedPrompt ->
                                                        viewModel.navigateBackView()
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
                                                    islandId = sheetSnap.islandId,
                                                    onDecisionFollowupSelected = { days ->
                                                        viewModel.stageDecisionFollowupDays(days)
                                                    },
                                                    onFormSubmit = { binding, draft, meta ->
                                                        viewModel.requestArenaAction(binding, draft, savedToast, meta)
                                                    },
                                                    onReorderRecords = { entity, sortField, orderedIds, onRollback ->
                                                        viewModel.reorderRecords(
                                                            islandId = sheetSnap.islandId,
                                                            entity = entity,
                                                            sortField = sortField,
                                                            orderedRecordIds = orderedIds,
                                                            onFailureRollback = onRollback,
                                                        )
                                                    },
                                                    draftStore = viewModel.draftStoreFor(sheetSnap.islandId),
                                                    activeViewId = state.activeRoute.viewId,
                                                    activeViewState = state.viewState,
                                                    lastErrorFormNodeId = state.lastSubmittedFormNodeId,
                                                ),
                                                serverFieldErrors = state.fieldErrors,
                                                isEditingLayout = false,
                                                isChinese = isChineseLocale,
                                            )
                                            Spacer(Modifier.height(16.dp))
                                        }
                                    }
                                }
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

            // --- Generic declarative action confirmation (Item113 E-DELETE-01) ---
            // Renders the `confirm` spec carried by any arena binding (decision-journal
            // "delete this choice" is the first consumer). Confirm replays the staged
            // binding through the normal execute path (soft-delete + toast + refresh);
            // cancel/dismiss drops it without executing, preserving the record.
            pendingArenaAction?.let { pending ->
                val spec = pending.binding.confirm
                if (spec != null) {
                    val dialogMessage = spec.message
                    val confirmLabel = spec.confirmLabel ?: stringResource(R.string.action_confirm)
                    val cancelLabel = spec.cancelLabel ?: stringResource(R.string.action_cancel)
                    AlertDialog(
                        onDismissRequest = { viewModel.cancelPendingArenaAction() },
                        title = { Text(spec.title) },
                        text = if (dialogMessage.isNullOrBlank()) {
                            null
                        } else {
                            { Text(dialogMessage) }
                        },
                        dismissButton = {
                            TextButton(onClick = { viewModel.cancelPendingArenaAction() }) {
                                Text(cancelLabel)
                            }
                        },
                        confirmButton = {
                            Button(
                                onClick = { viewModel.confirmPendingArenaAction() },
                                colors = if (spec.destructive) {
                                    ButtonDefaults.buttonColors(
                                        containerColor = MaterialTheme.colorScheme.error,
                                        contentColor = MaterialTheme.colorScheme.onError,
                                    )
                                } else {
                                    ButtonDefaults.buttonColors()
                                },
                            ) {
                                Text(confirmLabel)
                            }
                        },
                    )
                }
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
                    onAskAiRefineTheme = {
                        viewModel.setShowThemeSheet(false)
                        viewModel.openShaper(
                            if (isChineseLocale) "帮我微调当前小岛的主题风格" else "Refine this island's theme style",
                        )
                    },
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
                    agentSession = viewModel.agentSession,
                    reasoningCapability = state.activeReasoningCapability,
                    currentReasoningEffort = state.activeReasoningEffort,
                    onSelectReasoningEffort = { effort ->
                        viewModel.selectActiveReasoningEffort(effort)
                    },
                    initialShowMemoryManager = state.shaperOpenMemoryManager,
                )
            }

            if (showIslandSwitcher) {
                IslandSwitcherSheet(
                    islands = localizedIslands,
                    activeIslandId = state.activeIslandId,
                    showingTodaySpace = state.showTodaySpace,
                    unreadRoutineCount = state.unreadRoutineCount,
                    isChinese = isChineseLocale,
                    onSelectToday = {
                        showIslandSwitcher = false
                        viewModel.setShowTodaySpace(true)
                    },
                    onOpenRoutines = {
                        showIslandSwitcher = false
                        viewModel.openRoutineInbox()
                    },
                    onSelectIsland = { id ->
                        showIslandSwitcher = false
                        viewModel.selectIsland(id)
                    },
                    onMoveToTop = { id -> viewModel.moveIslandToTop(id) },
                    onMoveBy = { id, delta -> viewModel.moveIslandBy(id, delta) },
                    onCreateNew = {
                        showIslandSwitcher = false
                        viewModel.openShaper()
                    },
                    onOpenAiSettings = {
                        showIslandSwitcher = false
                        viewModel.setShowModelSheet(true)
                    },
                    onDismiss = { showIslandSwitcher = false },
                )
            }

            if (state.showModelSheet) {
                ModelSettingsSheet(
                    currentConfig = viewModel.engine.keyStore.getLlmConfig(),
                    llmClient = viewModel.llmClient,
                    onSave = { cfg -> viewModel.saveLlmConfig(cfg) },
                    currentWebSearchConfig = viewModel.getWebSearchConfig(),
                    onSaveWebSearchConfig = { wsCfg -> viewModel.saveWebSearchConfig(wsCfg) },
                    onDismiss = { viewModel.setShowModelSheet(false) },
                    initialReasoningCapability = state.activeReasoningCapability,
                    onModelsDiscovered = { providerId, baseUrl, models ->
                        viewModel.saveDiscoveredModelCapabilities(providerId, baseUrl, models)
                    },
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
                    checkinCards = state.decisionCheckinCards,
                    activeIslandId = state.activeIslandId,
                    activeIslandName = localizedActiveIsland?.name,
                    onPreviewEdit = { run -> viewModel.previewRoutineRunEdit(run) },
                    onConvertToTodo = { run -> viewModel.convertRoutineRunToTodo(run, isChineseLocale) },
                    onUpdateRunStatus = { runId, status -> viewModel.updateRoutineRunStatus(runId, status) },
                    onPinMiniWidget = { widget -> viewModel.pinMiniWidgetFromInbox(widget) },
                    onUpsertRoutine = { input -> viewModel.upsertRoutine(input, context) },
                    onToggleRoutineEnabled = { id, enabled -> viewModel.toggleRoutineEnabled(id, enabled, context) },
                    onDeleteRoutine = { id -> viewModel.deleteRoutine(id, context) },
                    onSubmitDecisionCheckin = { card, outcome, reflection ->
                        viewModel.submitDecisionCheckin(card, outcome, reflection, isChineseLocale)
                    },
                    onSnoozeDecisionCheckin = { card ->
                        viewModel.snoozeDecisionCheckin(card, isChineseLocale)
                    },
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
                    initialSource = state.dataToIslandSource,
                    sourceRevision = state.dataToIslandSourceRevision,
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
                    onPickFile = onPickDataFile,
                    onPickFolder = onPickDataFolder,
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
                    var primarySchemaEntity by remember(active.islandId) { mutableStateOf<String?>(null) }
                    LaunchedEffect(active.islandId) {
                        primarySchemaEntity = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
                            runCatching {
                                viewModel.engine.listIslandSchemaSummary(active.islandId)
                                    .entities.firstOrNull()?.entityId
                            }.getOrNull()
                        }
                    }
                    val entity = PrimaryFormResolver.resolveMarkdownSyncEntity(
                        arena = (state.backgroundSnapshot ?: state.snapshot)?.arena,
                        primarySchemaEntityId = primarySchemaEntity,
                    )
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

            state.pendingUserManualMemory?.let { pending ->
                val savedMsg = stringResource(R.string.user_manual_memory_saved)
                AlertDialog(
                    onDismissRequest = { viewModel.dismissPendingUserManualMemory() },
                    title = { Text(stringResource(R.string.user_manual_memory_confirm_title)) },
                    text = {
                        Text(stringResource(R.string.user_manual_memory_confirm_body, pending.summary))
                    },
                    dismissButton = {
                        TextButton(onClick = { viewModel.dismissPendingUserManualMemory() }) {
                            Text(stringResource(R.string.action_cancel))
                        }
                    },
                    confirmButton = {
                        Button(onClick = { viewModel.confirmPendingUserManualMemory(savedMsg) }) {
                            Text(stringResource(R.string.user_manual_memory_confirm_button))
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
                ModalBottomSheet(onDismissRequest = { viewModel.closeHistorySheet() }) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .dismissKeyboardOnOutsideTap(rootFocusManager, rootKeyboardController)
                            .nestedScroll(rootScrollDismissConnection)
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
                                        Text(
                                            RevisionHistoryCopy.summarize(
                                                raw = rev.summary,
                                                isEnglish = !isChineseLocale,
                                            ),
                                            fontWeight = FontWeight.Medium,
                                        )
                                        Text(
                                            RevisionHistoryCopy.timestampText(
                                                createdAtMs = rev.createdAt,
                                                isEnglish = !isChineseLocale,
                                                locale = Locale.getDefault(),
                                            ),
                                            style = MaterialTheme.typography.labelSmall,
                                            color = tokens.textSecondary,
                                        )
                                    }
                                    TextButton(
                                        onClick = { rollbackCandidate = rev },
                                        modifier = Modifier
                                            .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                                            .semantics {
                                                contentDescription =
                                                    RevisionHistoryCopy.rollbackAccessibilityLabel(
                                                        summary = rev.summary,
                                                        schemaRev = rev.schemaRev,
                                                        isEnglish = !isChineseLocale,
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

                rollbackCandidate?.let { candidate ->
                    val candidateEnglish = !isChineseLocale
                    AlertDialog(
                        onDismissRequest = { rollbackCandidate = null },
                        title = {
                            Text(if (candidateEnglish) "Confirm lossless rollback?" else "确认无损回滚？")
                        },
                        text = {
                            Text(
                                if (candidateEnglish) {
                                    "A shadow dry run verifies the rollback and appends a new HEAD revision. Existing records are never deleted."
                                } else {
                                    "将通过 Shadow Dry-Run 验证并追加新的 HEAD 版本，现有业务记录一行不删。"
                                },
                            )
                        },
                        dismissButton = {
                            TextButton(onClick = { rollbackCandidate = null }) {
                                Text(if (candidateEnglish) "Cancel" else "取消")
                            }
                        },
                        confirmButton = {
                            TextButton(
                                onClick = {
                                    // Item111: toast references the schema revision
                                    // rather than the raw ULID prefix.
                                    val toast = String.format(rolledBackFmt, "v${candidate.schemaRev}")
                                    rollbackCandidate = null
                                    viewModel.rollbackTo(candidate.revId, toast)
                                },
                            ) {
                                Text(
                                    RevisionHistoryCopy.rollbackActionLabel(
                                        schemaRev = candidate.schemaRev,
                                        isEnglish = candidateEnglish,
                                    ),
                                )
                            }
                        },
                    )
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
        Button(
            onClick = onRestoreSeeds,
            modifier = Modifier
                .fillMaxWidth()
                .sizeIn(minHeight = 48.dp),
        ) {
            Text(stringResource(R.string.hub_restore_seeds))
        }
        Spacer(Modifier.height(10.dp))
        OutlinedButton(
            onClick = onCreateWithShaper,
            modifier = Modifier
                .fillMaxWidth()
                .sizeIn(minHeight = 48.dp),
        ) {
            Text(stringResource(R.string.hub_new_island))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun IslandSwitcherSheet(
    islands: List<FfiIslandSummary>,
    activeIslandId: String?,
    showingTodaySpace: Boolean,
    unreadRoutineCount: Int,
    isChinese: Boolean,
    onSelectToday: () -> Unit,
    onOpenRoutines: () -> Unit,
    onSelectIsland: (String) -> Unit,
    onMoveToTop: (String) -> Unit,
    onMoveBy: (String, Int) -> Unit,
    onCreateNew: () -> Unit,
    onOpenAiSettings: () -> Unit,
    onDismiss: () -> Unit,
) {
    val theme = LocalHolmTheme.current
    val focusManager = LocalFocusManager.current
    val keyboardController = LocalSoftwareKeyboardController.current
    val scrollDismissConnection = rememberDismissKeyboardOnScrollConnection(focusManager, keyboardController)
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        containerColor = theme.bgSurface,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .dismissKeyboardOnOutsideTap(focusManager, keyboardController)
                .nestedScroll(scrollDismissConnection)
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = if (isChinese) "切换小岛" else "Switch Island",
                style = MaterialTheme.typography.titleLarge,
                color = theme.textPrimary,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.semantics { heading() },
            )

            // Top quick entries: Today + Routines
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                val todayLabel = if (isChinese) "今天" else "Today"
                Surface(
                    shape = RoundedCornerShape(theme.cornerRadius),
                    color = if (showingTodaySpace) theme.accent.copy(alpha = 0.14f) else theme.bgCard,
                    border = androidx.compose.foundation.BorderStroke(
                        1.dp,
                        if (showingTodaySpace) theme.accent else theme.border,
                    ),
                    modifier = Modifier
                        .weight(1f)
                        .sizeIn(minHeight = 52.dp)
                        .clip(RoundedCornerShape(theme.cornerRadius))
                        .clickable(onClick = onSelectToday)
                        .semantics {
                            contentDescription = todayLabel
                            stateDescription = if (showingTodaySpace) {
                                if (isChinese) "当前显示" else "Selected"
                            } else {
                                if (isChinese) "点击查看今天" else "Open Today"
                            }
                        },
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.Dashboard,
                            contentDescription = null,
                            tint = theme.accent,
                            modifier = Modifier.size(18.dp),
                        )
                        Text(
                            text = todayLabel,
                            style = MaterialTheme.typography.labelLarge,
                            color = theme.textPrimary,
                            fontWeight = FontWeight.Medium,
                        )
                    }
                }

                val routinesLabel = if (isChinese) "自动任务" else "Routines"
                Surface(
                    shape = RoundedCornerShape(theme.cornerRadius),
                    color = theme.bgCard,
                    border = androidx.compose.foundation.BorderStroke(1.dp, theme.border),
                    modifier = Modifier
                        .weight(1f)
                        .sizeIn(minHeight = 52.dp)
                        .clip(RoundedCornerShape(theme.cornerRadius))
                        .clickable(onClick = onOpenRoutines)
                        .semantics {
                            contentDescription = if (unreadRoutineCount > 0) {
                                if (isChinese) "$routinesLabel，$unreadRoutineCount 条新提醒" else "$routinesLabel, $unreadRoutineCount unread"
                            } else {
                                routinesLabel
                            }
                        },
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Outlined.EventRepeat,
                                contentDescription = null,
                                tint = theme.accent,
                                modifier = Modifier.size(18.dp),
                            )
                            Text(
                                text = routinesLabel,
                                style = MaterialTheme.typography.labelLarge,
                                color = theme.textPrimary,
                                fontWeight = FontWeight.Medium,
                            )
                        }
                        if (unreadRoutineCount > 0) {
                            Box(
                                modifier = Modifier
                                    .clip(RoundedCornerShape(10.dp))
                                    .background(theme.accent)
                                    .padding(horizontal = 6.dp, vertical = 2.dp),
                            ) {
                                Text(
                                    text = unreadRoutineCount.toString(),
                                    style = MaterialTheme.typography.labelSmall,
                                    color = theme.accentFg,
                                )
                            }
                        }
                    }
                }
            }

            HorizontalDivider(color = theme.border)

            // Equal list of all islands (zero "flagship" / "featured" marketing division)
            LazyColumn(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f, fill = false),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                items(islands, key = { it.islandId }) { island ->
                    val index = islands.indexOfFirst { it.islandId == island.islandId }
                    val isSelected = !showingTodaySpace && island.islandId == activeIslandId
                    var menuOpen by remember(island.islandId) { mutableStateOf(false) }

                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .sizeIn(minHeight = 52.dp)
                            .clip(RoundedCornerShape(theme.cornerRadius))
                            .background(if (isSelected) theme.accent.copy(alpha = 0.12f) else theme.bgCard)
                            .border(
                                1.dp,
                                if (isSelected) theme.accent else theme.border,
                                RoundedCornerShape(theme.cornerRadius),
                            )
                            .clickable { onSelectIsland(island.islandId) }
                            .padding(start = 12.dp, end = 4.dp, top = 6.dp, bottom = 6.dp)
                            .semantics {
                                contentDescription = island.name
                                stateDescription = if (isSelected) {
                                    if (isChinese) "当前小岛，${island.recordCount} 条记录" else "Active island, ${island.recordCount} records"
                                } else {
                                    if (isChinese) "${island.recordCount} 条记录" else "${island.recordCount} records"
                                }
                            },
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Icon(
                            imageVector = IconMapper.fromSymbolName(island.icon),
                            contentDescription = null,
                            tint = if (isSelected) theme.accent else theme.textSecondary,
                            modifier = Modifier.size(20.dp),
                        )
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = island.name,
                                style = MaterialTheme.typography.bodyLarge,
                                color = theme.textPrimary,
                                fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Medium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = if (isChinese) "${island.recordCount} 条记录" else "${island.recordCount} records",
                                style = MaterialTheme.typography.labelSmall,
                                color = theme.textSecondary,
                            )
                        }
                        if (isSelected) {
                            Icon(
                                imageVector = Icons.Outlined.Check,
                                contentDescription = null,
                                tint = theme.accent,
                                modifier = Modifier.size(18.dp),
                            )
                        }
                        if (islands.size > 1) {
                            Box {
                                IconButton(
                                    onClick = { menuOpen = true },
                                    modifier = Modifier
                                        .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                                        .semantics {
                                            contentDescription = if (isChinese) {
                                                "调整「${island.name}」顺序"
                                            } else {
                                                "Reorder ${island.name}"
                                            }
                                        },
                                ) {
                                    Icon(
                                        imageVector = Icons.Outlined.SwapVert,
                                        contentDescription = null,
                                        tint = theme.textSecondary,
                                        modifier = Modifier.size(18.dp),
                                    )
                                }
                                DropdownMenu(
                                    expanded = menuOpen,
                                    onDismissRequest = { menuOpen = false },
                                ) {
                                    DropdownMenuItem(
                                        text = { Text(stringResource(R.string.hub_move_to_top)) },
                                        enabled = index > 0,
                                        onClick = {
                                            menuOpen = false
                                            onMoveToTop(island.islandId)
                                        },
                                    )
                                    DropdownMenuItem(
                                        text = { Text(stringResource(R.string.hub_move_up)) },
                                        enabled = index > 0,
                                        onClick = {
                                            menuOpen = false
                                            onMoveBy(island.islandId, -1)
                                        },
                                    )
                                    DropdownMenuItem(
                                        text = { Text(stringResource(R.string.hub_move_down)) },
                                        enabled = index in 0 until islands.lastIndex,
                                        onClick = {
                                            menuOpen = false
                                            onMoveBy(island.islandId, 1)
                                        },
                                    )
                                }
                            }
                        }
                    }
                }
            }

            HorizontalDivider(color = theme.border)

            // Bottom quick actions: New Island + AI Settings
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                OutlinedButton(
                    onClick = onCreateNew,
                    modifier = Modifier
                        .weight(1f)
                        .sizeIn(minHeight = 48.dp)
                        .semantics {
                            contentDescription = if (isChinese) "新建小岛" else "New Island"
                        },
                ) {
                    Icon(Icons.Outlined.Add, contentDescription = null, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(4.dp))
                    Text(if (isChinese) "新建小岛" else "New Island")
                }
                TextButton(
                    onClick = onOpenAiSettings,
                    modifier = Modifier
                        .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                        .semantics {
                            contentDescription = if (isChinese) "AI 设置" else "AI Settings"
                        },
                ) {
                    Icon(Icons.Outlined.SmartToy, contentDescription = null, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(4.dp))
                    Text(stringResource(R.string.menu_model_settings))
                }
            }
        }
    }
}

@Composable
private fun QuickExportCardBar(
    islandId: String,
    isChinese: Boolean,
    onCopyPlainText: () -> Unit,
    onExportHtmlClick: () -> Unit,
    onSystemShareClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    val heading = when (islandId) {
        "weekend_handoff" -> if (isChinese) "交接卡片出口" else "Share Handoff Card"
        "object_afterlife" -> if (isChinese) "转赠与器物档案卡片" else "Pass-On & Care Card"
        else -> if (isChinese) "导出卡片" else "Export Card"
    }
    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(theme.cornerRadius))
            .background(theme.bgCard)
            .border(1.dp, theme.border, RoundedCornerShape(theme.cornerRadius))
            .padding(horizontal = 12.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(
            text = heading,
            style = MaterialTheme.typography.labelMedium,
            color = theme.textSecondary,
        )
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            val copyLabel = if (isChinese) "复制纯文本" else "Copy Text"
            OutlinedButton(
                onClick = onCopyPlainText,
                modifier = Modifier
                    .weight(1f)
                    .sizeIn(minHeight = 48.dp)
                    .semantics { contentDescription = copyLabel },
            ) {
                Icon(Icons.Outlined.ContentCopy, contentDescription = null, modifier = Modifier.size(15.dp))
                Spacer(Modifier.width(4.dp))
                Text(copyLabel, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelMedium)
            }
            val htmlLabel = if (isChinese) "导出 HTML" else "HTML"
            OutlinedButton(
                onClick = onExportHtmlClick,
                modifier = Modifier
                    .weight(1f)
                    .sizeIn(minHeight = 48.dp)
                    .semantics { contentDescription = htmlLabel },
            ) {
                Icon(Icons.Outlined.Download, contentDescription = null, modifier = Modifier.size(15.dp))
                Spacer(Modifier.width(4.dp))
                Text(htmlLabel, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelMedium)
            }
            val shareLabel = if (isChinese) "系统分享" else "Share"
            Button(
                onClick = onSystemShareClick,
                modifier = Modifier
                    .weight(1f)
                    .sizeIn(minHeight = 48.dp)
                    .semantics { contentDescription = shareLabel },
            ) {
                Icon(Icons.Outlined.Share, contentDescription = null, modifier = Modifier.size(15.dp))
                Spacer(Modifier.width(4.dp))
                Text(shareLabel, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelMedium)
            }
        }
    }
}

/**
 * Pure-Canvas Kyoto woodblock vermilion seal stamp (`朱砂印`) rendered in the `user_manual`
 * header (Design v2 §3.2 #7). Never relies on external image assets.
 */
@Composable
private fun KyotoSealHeaderStrip(
    chapterKey: String?,
    isChinese: Boolean,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    val vermilion = Color(0xFFB43B2E)
    val sealGlyph = when (chapterKey?.lowercase()) {
        "rhythm" -> "慢"
        "communication" -> "语"
        "focus" -> "静"
        "recharge" -> "醒"
        else -> "己"
    }
    Row(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(theme.cornerRadius))
            .background(theme.bgCard)
            .border(1.dp, theme.border, RoundedCornerShape(theme.cornerRadius))
            .padding(horizontal = 14.dp, vertical = 10.dp)
            .semantics {
                contentDescription = if (isChinese) "自我使用说明书朱砂印：$sealGlyph" else "Owner's manual seal stamp"
            },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                text = if (isChinese) "和纸手记 · 只给自己看" else "Washi Manual · Private Edition",
                style = MaterialTheme.typography.labelMedium,
                color = theme.textSecondary,
                fontFamily = FontFamily.Serif,
            )
            Text(
                text = if (isChinese) "留白处写下你的节奏、边界与充电方式" else "Write your rhythms, boundaries, and recharge rituals",
                style = MaterialTheme.typography.bodySmall,
                color = theme.textPrimary,
                fontFamily = FontFamily.Serif,
            )
        }
        Spacer(Modifier.width(10.dp))
        Box(
            modifier = Modifier.size(40.dp),
            contentAlignment = Alignment.Center,
        ) {
            Canvas(modifier = Modifier.fillMaxSize()) {
                val stroke = 2.2.dp.toPx()
                drawRoundRect(
                    color = vermilion.copy(alpha = 0.08f),
                    topLeft = Offset(stroke / 2f, stroke / 2f),
                    size = Size(size.width - stroke, size.height - stroke),
                    cornerRadius = CornerRadius(4.dp.toPx(), 4.dp.toPx()),
                )
                drawRoundRect(
                    color = vermilion,
                    topLeft = Offset(stroke / 2f, stroke / 2f),
                    size = Size(size.width - stroke, size.height - stroke),
                    cornerRadius = CornerRadius(4.dp.toPx(), 4.dp.toPx()),
                    style = Stroke(width = stroke),
                )
                // Inner hairline seal frame
                val inset = 4.5.dp.toPx()
                drawRoundRect(
                    color = vermilion.copy(alpha = 0.55f),
                    topLeft = Offset(inset, inset),
                    size = Size(size.width - inset * 2, size.height - inset * 2),
                    cornerRadius = CornerRadius(2.dp.toPx(), 2.dp.toPx()),
                    style = Stroke(width = 0.8.dp.toPx()),
                )
            }
            Text(
                text = sealGlyph,
                color = vermilion,
                fontSize = 18.sp,
                fontWeight = FontWeight.Bold,
                fontFamily = FontFamily.Serif,
            )
        }
    }
}
