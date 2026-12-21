package app.holm.ui

import android.content.Context
import android.content.res.Configuration
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import app.holm.agent.AgentCanvasFocus
import app.holm.agent.AgentConversationMessage
import app.holm.agent.AgentLoopMechanics
import app.holm.agent.AgentMessageRole
import app.holm.agent.AgentPendingImage
import app.holm.agent.AgentRoutineItem
import app.holm.agent.AgentRoutineRunItem
import app.holm.agent.AgentSandboxPreview
import app.holm.agent.AgentSseTransport
import app.holm.agent.HolmAgentSession
import app.holm.agent.MiniWidgetPayload
import app.holm.agent.SmartFormFillProvider
import app.holm.core.DeepLinkParser
import app.holm.core.HolmAndroidEngine
import app.holm.core.HolmDeepLink
import app.holm.core.LlmConfig
import app.holm.core.SeedAssets
import app.holm.media.LocalVisualGenerator
import app.holm.media.Tier2ImageGenRequest
import app.holm.network.LlmHttpClient
import app.holm.primitives.HolmFormHelpers
import app.holm.primitives.SmartFormFillOutcome
import app.holm.reminders.ReminderScheduler
import app.holm.shaper.ShaperController
import app.holm.sync.SyncCoordinator
import app.holm.theme.HolmThemeSpec
import app.holm.today.TodayIslandTileData
import app.holm.today.TodaySpaceLayoutHelper
import app.holm.today.TodaySpacePinItem
import app.holm.today.TodaySpaceUiState
import app.holm.widget.IslandOrderHelper
import app.holm.widget.WidgetIslandSummary
import app.holm.widget.WidgetSnapshot
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.holm_ffi.FfiAgentToolProfile
import uniffi.holm_ffi.FfiSmartFormMode
import uniffi.holm_ffi.FfiActionBinding
import uniffi.holm_ffi.FfiBlueprintImportPreview
import uniffi.holm_ffi.FfiChartTypeChoice
import uniffi.holm_ffi.FfiCrossIslandCapability
import uniffi.holm_ffi.FfiCrossIslandStepStatus
import uniffi.holm_ffi.FfiDesktopColumnChoice
import uniffi.holm_ffi.FfiDesktopLayoutMode
import uniffi.holm_ffi.FfiEvolutionFrame
import uniffi.holm_ffi.FfiForkIslandRequest
import uniffi.holm_ffi.FfiHolmValue
import uniffi.holm_ffi.FfiHtmlExportMode
import uniffi.holm_ffi.FfiImportPreview
import uniffi.holm_ffi.FfiInsertedRecordRef
import uniffi.holm_ffi.FfiIslandSnapshot
import uniffi.holm_ffi.FfiIslandSummary
import uniffi.holm_ffi.FfiLayoutTweakKind
import uniffi.holm_ffi.FfiLayoutTweakRequest
import uniffi.holm_ffi.FfiNavigationInstruction
import uniffi.holm_ffi.FfiRevisionInfo
import uniffi.holm_ffi.FfiStoredThemePack
import uniffi.holm_ffi.FfiThemeBanner
import uniffi.holm_ffi.FfiThemeDensity
import uniffi.holm_ffi.FfiThemeSpec
import uniffi.holm_ffi.FfiThemeStyle
import uniffi.holm_ffi.FfiThemeSurface
import uniffi.holm_ffi.FfiThemeTypography
import app.holm.theme.BannerStyle
import app.holm.theme.DensityKnob
import app.holm.theme.SurfaceKnob
import app.holm.theme.ThemeStyle
import app.holm.theme.TypographyKnob

data class UndoTicket(
    val islandId: String,
    val records: List<FfiInsertedRecordRef>,
    val message: String,
)

data class RouteEntry(
    val viewId: String,
    val params: Map<String, FfiHolmValue> = emptyMap(),
)

data class PendingImportFile(
    val content: String,
    val preview: FfiImportPreview,
)

data class PendingBlueprintClone(
    val payload: String,
    val preview: FfiBlueprintImportPreview,
)

data class PendingCrossIslandGrant(
    val sourceIslandId: String,
    val targetIslandId: String,
    val capability: FfiCrossIslandCapability,
    val message: String,
    val note: String?,
)

internal fun FfiThemeSpec.toKotlin(): HolmThemeSpec = HolmThemeSpec(
    style = when (style) {
        FfiThemeStyle.NATIVE -> ThemeStyle.NATIVE
        FfiThemeStyle.EDITORIAL_PAPER -> ThemeStyle.EDITORIAL_PAPER
        FfiThemeStyle.SWISS_BRUTAL -> ThemeStyle.SWISS_BRUTAL
        FfiThemeStyle.CYBER_TELEMETRY -> ThemeStyle.CYBER_TELEMETRY
        FfiThemeStyle.BENTO_GLASS -> ThemeStyle.BENTO_GLASS
        FfiThemeStyle.EINK_MONO -> ThemeStyle.EINK_MONO
        FfiThemeStyle.WASHI_JOURNAL -> ThemeStyle.WASHI_JOURNAL
        FfiThemeStyle.RETRO_ARCADE -> ThemeStyle.RETRO_ARCADE
        FfiThemeStyle.FILM_STUDIO -> ThemeStyle.FILM_STUDIO
        FfiThemeStyle.BOTANICAL_ZEN -> ThemeStyle.BOTANICAL_ZEN
        FfiThemeStyle.BLUEPRINT_ARCH -> ThemeStyle.BLUEPRINT_ARCH
        FfiThemeStyle.WARM_CLAY -> ThemeStyle.WARM_CLAY
    },
    accent = accent,
    surface = when (surface) {
        FfiThemeSurface.AUTO -> SurfaceKnob.AUTO
        FfiThemeSurface.CLEAN -> SurfaceKnob.CLEAN
        FfiThemeSurface.TEXTURED -> SurfaceKnob.TEXTURED
        FfiThemeSurface.GLASS -> SurfaceKnob.GLASS
        FfiThemeSurface.FLAT -> SurfaceKnob.FLAT
    },
    typography = when (typography) {
        FfiThemeTypography.AUTO -> TypographyKnob.AUTO
        FfiThemeTypography.SANS -> TypographyKnob.SANS
        FfiThemeTypography.SERIF -> TypographyKnob.SERIF
        FfiThemeTypography.MONO -> TypographyKnob.MONO
        FfiThemeTypography.ROUNDED -> TypographyKnob.ROUNDED
    },
    density = when (density) {
        FfiThemeDensity.COMFORTABLE -> DensityKnob.COMFORTABLE
        FfiThemeDensity.COMPACT -> DensityKnob.COMPACT
    },
    banner = when (banner) {
        FfiThemeBanner.NONE -> BannerStyle.NONE
        FfiThemeBanner.HORIZON -> BannerStyle.HORIZON
        FfiThemeBanner.GRID -> BannerStyle.GRID
        FfiThemeBanner.DOTS -> BannerStyle.DOTS
        FfiThemeBanner.WASH -> BannerStyle.WASH
    },
    progressStyle = when (progressStyle) {
        uniffi.holm_ffi.FfiThemeProgressStyle.AUTO -> app.holm.theme.ThemeProgressStyle.AUTO
        uniffi.holm_ffi.FfiThemeProgressStyle.BAR_ROUNDED -> app.holm.theme.ThemeProgressStyle.BAR_ROUNDED
        uniffi.holm_ffi.FfiThemeProgressStyle.BAR_SHARP -> app.holm.theme.ThemeProgressStyle.BAR_SHARP
        uniffi.holm_ffi.FfiThemeProgressStyle.SEGMENTED -> app.holm.theme.ThemeProgressStyle.SEGMENTED
        uniffi.holm_ffi.FfiThemeProgressStyle.TICKS -> app.holm.theme.ThemeProgressStyle.TICKS
        uniffi.holm_ffi.FfiThemeProgressStyle.INK_BRUSH -> app.holm.theme.ThemeProgressStyle.INK_BRUSH
    },
    dividerStyle = when (dividerStyle) {
        uniffi.holm_ffi.FfiThemeDividerStyle.AUTO -> app.holm.theme.ThemeDividerStyle.AUTO
        uniffi.holm_ffi.FfiThemeDividerStyle.HAIRLINE -> app.holm.theme.ThemeDividerStyle.HAIRLINE
        uniffi.holm_ffi.FfiThemeDividerStyle.DASHED -> app.holm.theme.ThemeDividerStyle.DASHED
        uniffi.holm_ffi.FfiThemeDividerStyle.DOUBLE_RULE -> app.holm.theme.ThemeDividerStyle.DOUBLE_RULE
        uniffi.holm_ffi.FfiThemeDividerStyle.DOTTED -> app.holm.theme.ThemeDividerStyle.DOTTED
        uniffi.holm_ffi.FfiThemeDividerStyle.SPACER -> app.holm.theme.ThemeDividerStyle.SPACER
    },
    chartGeometry = when (chartGeometry) {
        uniffi.holm_ffi.FfiThemeChartGeometry.AUTO -> app.holm.theme.ThemeChartGeometry.AUTO
        uniffi.holm_ffi.FfiThemeChartGeometry.SMOOTH -> app.holm.theme.ThemeChartGeometry.SMOOTH
        uniffi.holm_ffi.FfiThemeChartGeometry.CRISP -> app.holm.theme.ThemeChartGeometry.CRISP
        uniffi.holm_ffi.FfiThemeChartGeometry.STEPPED -> app.holm.theme.ThemeChartGeometry.STEPPED
        uniffi.holm_ffi.FfiThemeChartGeometry.CAPSULE -> app.holm.theme.ThemeChartGeometry.CAPSULE
        uniffi.holm_ffi.FfiThemeChartGeometry.HATCHED -> app.holm.theme.ThemeChartGeometry.HATCHED
    },
    elevationModel = when (elevationModel) {
        uniffi.holm_ffi.FfiThemeElevationModel.AUTO -> app.holm.theme.ThemeElevationModel.AUTO
        uniffi.holm_ffi.FfiThemeElevationModel.FLAT -> app.holm.theme.ThemeElevationModel.FLAT
        uniffi.holm_ffi.FfiThemeElevationModel.SOFT_SHADOW -> app.holm.theme.ThemeElevationModel.SOFT_SHADOW
        uniffi.holm_ffi.FfiThemeElevationModel.HARD_OFFSET -> app.holm.theme.ThemeElevationModel.HARD_OFFSET
        uniffi.holm_ffi.FfiThemeElevationModel.FROSTED -> app.holm.theme.ThemeElevationModel.FROSTED
        uniffi.holm_ffi.FfiThemeElevationModel.RECESSED -> app.holm.theme.ThemeElevationModel.RECESSED
    },
)

private fun HolmThemeSpec.toFfi(): FfiThemeSpec = FfiThemeSpec(
    style = when (style) {
        ThemeStyle.NATIVE -> FfiThemeStyle.NATIVE
        ThemeStyle.EDITORIAL_PAPER -> FfiThemeStyle.EDITORIAL_PAPER
        ThemeStyle.SWISS_BRUTAL -> FfiThemeStyle.SWISS_BRUTAL
        ThemeStyle.CYBER_TELEMETRY -> FfiThemeStyle.CYBER_TELEMETRY
        ThemeStyle.BENTO_GLASS -> FfiThemeStyle.BENTO_GLASS
        ThemeStyle.EINK_MONO -> FfiThemeStyle.EINK_MONO
        ThemeStyle.WASHI_JOURNAL -> FfiThemeStyle.WASHI_JOURNAL
        ThemeStyle.RETRO_ARCADE -> FfiThemeStyle.RETRO_ARCADE
        ThemeStyle.FILM_STUDIO -> FfiThemeStyle.FILM_STUDIO
        ThemeStyle.BOTANICAL_ZEN -> FfiThemeStyle.BOTANICAL_ZEN
        ThemeStyle.BLUEPRINT_ARCH -> FfiThemeStyle.BLUEPRINT_ARCH
        ThemeStyle.WARM_CLAY -> FfiThemeStyle.WARM_CLAY
    },
    accent = if (style == ThemeStyle.EINK_MONO) null else accent,
    surface = when (surface) {
        SurfaceKnob.AUTO -> FfiThemeSurface.AUTO
        SurfaceKnob.CLEAN -> FfiThemeSurface.CLEAN
        SurfaceKnob.TEXTURED -> FfiThemeSurface.TEXTURED
        SurfaceKnob.GLASS -> FfiThemeSurface.GLASS
        SurfaceKnob.FLAT -> FfiThemeSurface.FLAT
    },
    typography = when (typography) {
        TypographyKnob.AUTO -> FfiThemeTypography.AUTO
        TypographyKnob.SANS -> FfiThemeTypography.SANS
        TypographyKnob.SERIF -> FfiThemeTypography.SERIF
        TypographyKnob.MONO -> FfiThemeTypography.MONO
        TypographyKnob.ROUNDED -> FfiThemeTypography.ROUNDED
    },
    density = when (density) {
        DensityKnob.COMFORTABLE -> FfiThemeDensity.COMFORTABLE
        DensityKnob.COMPACT -> FfiThemeDensity.COMPACT
    },
    banner = when (banner) {
        BannerStyle.NONE -> FfiThemeBanner.NONE
        BannerStyle.HORIZON -> FfiThemeBanner.HORIZON
        BannerStyle.GRID -> FfiThemeBanner.GRID
        BannerStyle.DOTS -> FfiThemeBanner.DOTS
        BannerStyle.WASH -> FfiThemeBanner.WASH
    },
    progressStyle = when (progressStyle) {
        app.holm.theme.ThemeProgressStyle.AUTO -> uniffi.holm_ffi.FfiThemeProgressStyle.AUTO
        app.holm.theme.ThemeProgressStyle.BAR_ROUNDED -> uniffi.holm_ffi.FfiThemeProgressStyle.BAR_ROUNDED
        app.holm.theme.ThemeProgressStyle.BAR_SHARP -> uniffi.holm_ffi.FfiThemeProgressStyle.BAR_SHARP
        app.holm.theme.ThemeProgressStyle.SEGMENTED -> uniffi.holm_ffi.FfiThemeProgressStyle.SEGMENTED
        app.holm.theme.ThemeProgressStyle.TICKS -> uniffi.holm_ffi.FfiThemeProgressStyle.TICKS
        app.holm.theme.ThemeProgressStyle.INK_BRUSH -> uniffi.holm_ffi.FfiThemeProgressStyle.INK_BRUSH
    },
    dividerStyle = when (dividerStyle) {
        app.holm.theme.ThemeDividerStyle.AUTO -> uniffi.holm_ffi.FfiThemeDividerStyle.AUTO
        app.holm.theme.ThemeDividerStyle.HAIRLINE -> uniffi.holm_ffi.FfiThemeDividerStyle.HAIRLINE
        app.holm.theme.ThemeDividerStyle.DASHED -> uniffi.holm_ffi.FfiThemeDividerStyle.DASHED
        app.holm.theme.ThemeDividerStyle.DOUBLE_RULE -> uniffi.holm_ffi.FfiThemeDividerStyle.DOUBLE_RULE
        app.holm.theme.ThemeDividerStyle.DOTTED -> uniffi.holm_ffi.FfiThemeDividerStyle.DOTTED
        app.holm.theme.ThemeDividerStyle.SPACER -> uniffi.holm_ffi.FfiThemeDividerStyle.SPACER
    },
    chartGeometry = when (chartGeometry) {
        app.holm.theme.ThemeChartGeometry.AUTO -> uniffi.holm_ffi.FfiThemeChartGeometry.AUTO
        app.holm.theme.ThemeChartGeometry.SMOOTH -> uniffi.holm_ffi.FfiThemeChartGeometry.SMOOTH
        app.holm.theme.ThemeChartGeometry.CRISP -> uniffi.holm_ffi.FfiThemeChartGeometry.CRISP
        app.holm.theme.ThemeChartGeometry.STEPPED -> uniffi.holm_ffi.FfiThemeChartGeometry.STEPPED
        app.holm.theme.ThemeChartGeometry.CAPSULE -> uniffi.holm_ffi.FfiThemeChartGeometry.CAPSULE
        app.holm.theme.ThemeChartGeometry.HATCHED -> uniffi.holm_ffi.FfiThemeChartGeometry.HATCHED
    },
    elevationModel = when (elevationModel) {
        app.holm.theme.ThemeElevationModel.AUTO -> uniffi.holm_ffi.FfiThemeElevationModel.AUTO
        app.holm.theme.ThemeElevationModel.FLAT -> uniffi.holm_ffi.FfiThemeElevationModel.FLAT
        app.holm.theme.ThemeElevationModel.SOFT_SHADOW -> uniffi.holm_ffi.FfiThemeElevationModel.SOFT_SHADOW
        app.holm.theme.ThemeElevationModel.HARD_OFFSET -> uniffi.holm_ffi.FfiThemeElevationModel.HARD_OFFSET
        app.holm.theme.ThemeElevationModel.FROSTED -> uniffi.holm_ffi.FfiThemeElevationModel.FROSTED
        app.holm.theme.ThemeElevationModel.RECESSED -> uniffi.holm_ffi.FfiThemeElevationModel.RECESSED
    },
)

/** Deterministic helper resolving the active theme during Shaper sandbox preview. */
internal fun resolveShaperPreviewTheme(
    activeTheme: HolmThemeSpec,
    previewTheme: HolmThemeSpec?,
): HolmThemeSpec = previewTheme ?: activeTheme

/** Maps `FfiChangeScope` to a concise localized scope tag (including `[主题]` / `[Theme]`). */
internal fun localizedChangeScopeLabel(scope: uniffi.holm_ffi.FfiChangeScope, isEnglish: Boolean): String =
    when (scope) {
        uniffi.holm_ffi.FfiChangeScope.META -> if (isEnglish) "Meta" else "元信息"
        uniffi.holm_ffi.FfiChangeScope.THEME -> if (isEnglish) "Theme" else "主题"
        uniffi.holm_ffi.FfiChangeScope.SCHEMA -> "Schema"
        uniffi.holm_ffi.FfiChangeScope.STATE -> if (isEnglish) "State" else "状态"
        uniffi.holm_ffi.FfiChangeScope.QUERY -> if (isEnglish) "Query" else "查询"
        uniffi.holm_ffi.FfiChangeScope.ACTION -> if (isEnglish) "Action" else "动作"
        uniffi.holm_ffi.FfiChangeScope.VIEW -> if (isEnglish) "View" else "视图"
    }

data class HolmUiState(
    val islands: List<FfiIslandSummary> = emptyList(),
    val activeIslandId: String? = null,
    val snapshot: FfiIslandSnapshot? = null,
    val viewStack: List<RouteEntry> = listOf(RouteEntry("home")),
    val viewState: Map<String, FfiHolmValue> = emptyMap(),
    val fieldErrors: Map<String, String> = emptyMap(),
    val themeSpec: HolmThemeSpec = HolmThemeSpec(),
    val previewThemeSpec: HolmThemeSpec? = null,
    val revisions: List<FfiRevisionInfo> = emptyList(),
    val pendingImport: PendingImportFile? = null,
    val pendingBlueprintClone: PendingBlueprintClone? = null,
    val pendingCrossIslandGrant: PendingCrossIslandGrant? = null,
    val undoTicket: UndoTicket? = null,
    val bannerMessage: String? = null,
    val errorMessage: String? = null,
    val pendingDeepLinkNotice: String? = null,
    val showShaperSheet: Boolean = false,
    val shaperInitialPrompt: String = "",
    val showThemeSheet: Boolean = false,
    val showModelSheet: Boolean = false,
    val showSyncSheet: Boolean = false,
    val showRemindersSheet: Boolean = false,
    val showHistorySheet: Boolean = false,
    val showQrScanner: Boolean = false,
    // v0.5.0 Stage-2 integrations
    val showDataToIslandSheet: Boolean = false,
    val showMarkdownSyncSheet: Boolean = false,
    val showEvolutionSheet: Boolean = false,
    val showThemePackSheet: Boolean = false,
    val isEditingLayout: Boolean = false,
    val layoutErrorMessage: String? = null,
    val layoutUndoPrevRevId: String? = null,
    val layoutUndoIslandId: String? = null,
    val layoutUndoMessage: String? = null,
    val evolutionFrames: List<FfiEvolutionFrame> = emptyList(),
    val evolutionErrorMessage: String? = null,
    val themePacks: List<FfiStoredThemePack> = emptyList(),
    val deleteTargetIsland: FfiIslandSummary? = null,
    // v0.6.0 Today Space, Read-Only Routine Briefings & Local Cover Generator
    val showTodaySpace: Boolean = false,
    val todaySpaceState: TodaySpaceUiState = TodaySpaceUiState(),
    val showRoutineInboxSheet: Boolean = false,
    val routines: List<AgentRoutineItem> = emptyList(),
    val routineRuns: List<AgentRoutineRunItem> = emptyList(),
    val pendingTier2CoverRequest: Tier2ImageGenRequest? = null,
    val loading: Boolean = false,
) {
    val activeRoute: RouteEntry get() = viewStack.lastOrNull() ?: RouteEntry("home")
    val activeIsland: FfiIslandSummary? get() = islands.firstOrNull { it.islandId == activeIslandId }
    val effectiveTheme: HolmThemeSpec get() = previewThemeSpec ?: themeSpec
    val unreadRoutineCount: Int get() = routineRuns.count { it.isUnread }
}

class HolmViewModel(
    val engine: HolmAndroidEngine,
    val llmClient: LlmHttpClient,
    val shaperController: ShaperController,
    val syncCoordinator: SyncCoordinator,
) : ViewModel() {
    private val _state = MutableStateFlow(
        HolmUiState(
            themeSpec = HolmThemeSpec.fromJson(engine.keyStore.getGlobalThemeJson()),
        ),
    )
    val state: StateFlow<HolmUiState> = _state.asStateFlow()

    private var snapshotSeq: ULong = 1uL
    private var appContext: Context? = null
    private var allowTodayRecommendations = true

    fun attachAppContext(context: Context) {
        appContext = context.applicationContext
    }

    private val agentTransport = AgentSseTransport(
        llmClient = llmClient,
        compactMenuProvider = {
            runCatching { engine.agentCompactToolsMenu(FfiAgentToolProfile.FULL) }.getOrDefault("")
        },
    )

    /**
     * Shared Pi-style native session serving the bottom floating pill bar, Shaper sheet,
     * and canvas long-press focus menu (Design v3 §2.1 & §7.2 WS-4).
     */
    val agentSession: HolmAgentSession = HolmAgentSession(
        engine = engine.asAgentEngineBridge(),
        transport = agentTransport,
        configProvider = { engine.keyStore.getLlmConfig() },
        scope = viewModelScope,
        ioDispatcher = Dispatchers.IO,
        onDataMutated = { targetId ->
            refreshIslands(selectIslandId = targetId ?: _state.value.activeIslandId)
        },
        onOpenShaperRequested = { preview ->
            _state.update {
                it.copy(
                    showShaperSheet = true,
                    shaperInitialPrompt = preview.summary,
                )
            }
        },
        onReminderReconcileNeeded = {
            appContext?.let { ctx -> reconcileReminders(ctx) }
        },
    )

    init {
        refreshIslands()
    }

    /**
     * Builds the [SmartFormFillProvider] injected into `ArenaRenderer` forms.
     * - Automatically falls back to offline Rust `extractSmartFormOffline` when unconfigured/offline.
     * - Performs at most 1 self-heal retry in Kotlin when Rust reports non-empty `diagnostics` (P2-8).
     * - Silently protects manual fields and never auto-submits.
     */
    fun buildSmartFormFillProvider(islandId: String): SmartFormFillProvider {
        val cfg = engine.keyStore.getLlmConfig()
        val bridge = engine.asSmartFormEngineBridge()
        return SmartFormFillProvider(
            isModelConfigured = cfg.isConfigured,
            onOpenModelSettings = { setShowModelSheet(true) },
            fill = { entity, mode, userText, currentValues, attachedImage ->
                val latestCfg = engine.keyStore.getLlmConfig()
                val nowMs = System.currentTimeMillis()
                val tz = java.util.TimeZone.getDefault().getOffset(nowMs) / 1000
                val currentJson = HolmFormHelpers.draftToJson(currentValues)
                if (!latestCfg.isConfigured) {
                    return@SmartFormFillProvider withContext(Dispatchers.IO) {
                        val offline = bridge.extractOffline(islandId, entity, currentJson, userText, nowMs, tz)
                        HolmFormHelpers.parseSmartFormFillResult(
                            resultJson = offline.resultJson,
                            diagnostics = offline.diagnostics,
                            isOfflineFallback = true,
                        )
                    }
                }
                val promptContext = withContext(Dispatchers.IO) {
                    runCatching {
                        bridge.buildPromptContext(islandId, entity, mode, userText, currentJson, nowMs, tz)
                    }.getOrDefault("")
                }
                val sys = "You fill a structured form. Return ONLY a JSON object with keys {\"fields\":{...},\"estimated\":[...],\"notes\":{...},\"quick_adjustments\":[{\"field\":\"...\",\"label\":\"...\",\"value\":...}]}. Never overwrite non-empty current_values."
                val messages = listOf(
                    AgentConversationMessage(
                        role = AgentMessageRole.USER,
                        contentText = promptContext,
                        imageDataUrl = attachedImage?.dataUrl,
                    ),
                )
                val firstResp = agentTransport.sendTurn(
                    config = latestCfg,
                    systemPrompt = sys,
                    messages = messages,
                    toolsJson = null,
                    useJsonProtocol = false,
                    stripImages = attachedImage == null,
                    onTextDelta = {},
                )
                when (firstResp) {
                    is app.holm.agent.AgentLlmTurnResult.Failure -> {
                        withContext(Dispatchers.IO) {
                            val offline = bridge.extractOffline(islandId, entity, currentJson, userText, nowMs, tz)
                            HolmFormHelpers.parseSmartFormFillResult(
                                resultJson = offline.resultJson,
                                diagnostics = offline.diagnostics,
                                isOfflineFallback = true,
                            )
                        }
                    }
                    is app.holm.agent.AgentLlmTurnResult.Success -> {
                        val cleaned = AgentLoopMechanics.stripMarkdownCodeFence(firstResp.text)
                        var merged = withContext(Dispatchers.IO) {
                            bridge.validateAndMerge(islandId, entity, currentJson, cleaned)
                        }
                        // Host-level single self-heal retry when Rust returns diagnostics (Design v3 P2-8).
                        if (merged.diagnostics.isNotEmpty()) {
                            val repairMsg = listOf(
                                AgentConversationMessage(
                                    role = AgentMessageRole.USER,
                                    contentText = "$promptContext\n\nPrevious output had issues: ${merged.diagnostics.joinToString("; ")}. Return corrected JSON only.",
                                ),
                            )
                            val retryResp = agentTransport.sendTurn(
                                config = latestCfg,
                                systemPrompt = sys,
                                messages = repairMsg,
                                toolsJson = null,
                                useJsonProtocol = false,
                                stripImages = true,
                                onTextDelta = {},
                            )
                            if (retryResp is app.holm.agent.AgentLlmTurnResult.Success) {
                                val retryClean = AgentLoopMechanics.stripMarkdownCodeFence(retryResp.text)
                                merged = withContext(Dispatchers.IO) {
                                    bridge.validateAndMerge(islandId, entity, currentJson, retryClean)
                                }
                            }
                        }
                        HolmFormHelpers.parseSmartFormFillResult(
                            resultJson = merged.resultJson,
                            diagnostics = merged.diagnostics,
                            isOfflineFallback = merged.isOfflineFallback,
                        )
                    }
                }
            },
        )
    }

    fun focusBlockForAgent(nodeId: String, recordId: String?, label: String) {
        agentSession.setCanvasFocus(AgentCanvasFocus(nodeId = nodeId, recordId = recordId, label = label))
    }

    fun startNewAgentConversation() {
        agentSession.startNewSession()
    }

    fun refreshIslands(selectIslandId: String? = null) {
        viewModelScope.launch {
            val (list, currentId, effectiveTheme) = withContext(Dispatchers.IO) {
                val islands = runCatching { engine.listIslands() }.getOrElse { emptyList() }
                val resolvedId = selectIslandId
                    ?: _state.value.activeIslandId?.takeIf { id -> islands.any { it.islandId == id } }
                    ?: islands.firstOrNull()?.islandId
                val resolvedTheme = resolvedId?.let { id ->
                    runCatching { engine.getIslandTheme(id).toKotlin() }.getOrNull()
                        ?.also { engine.keyStore.saveIslandThemeJson(id, it.toJson()) }
                        ?: HolmThemeSpec.fromJson(engine.keyStore.getIslandThemeJson(id))
                } ?: HolmThemeSpec.fromJson(engine.keyStore.getGlobalThemeJson())
                Triple(islands, resolvedId, resolvedTheme)
            }

            _state.update {
                it.copy(
                    islands = list,
                    activeIslandId = currentId,
                    themeSpec = effectiveTheme,
                    previewThemeSpec = null,
                )
            }
            if (currentId != null) {
                agentSession.attachIsland(currentId)
                loadSnapshot(currentId, RouteEntry("home"), resetStack = true)
            } else {
                agentSession.attachIsland(null)
                _state.update { it.copy(snapshot = null) }
            }
            refreshRoutinesAndInbox()
            refreshTodaySpace(list)
        }
    }

    fun restoreStarterSeeds(context: Context, restoredMessage: String) {
        viewModelScope.launch {
            _state.update { it.copy(loading = true) }
            val result = withContext(Dispatchers.IO) {
                runCatching {
                    val seeds = SeedAssets.loadAllSeeds(context)
                    engine.restoreSeeds(seeds)
                }
            }
            result.onSuccess {
                _state.update { it.copy(bannerMessage = restoredMessage, loading = false) }
                refreshIslands()
            }.onFailure { err ->
                _state.update { it.copy(errorMessage = err.message, loading = false) }
            }
        }
    }

    fun moveIslandToTop(islandId: String) {
        val currentIds = _state.value.islands.map { it.islandId }
        val nextIds = IslandOrderHelper.moveToTop(currentIds, islandId)
        if (nextIds != currentIds) {
            reorderIslands(nextIds)
        }
    }

    fun moveIslandBy(islandId: String, delta: Int) {
        val currentIds = _state.value.islands.map { it.islandId }
        val nextIds = IslandOrderHelper.moveBy(currentIds, islandId, delta)
        if (nextIds != currentIds) {
            reorderIslands(nextIds)
        }
    }

    fun reorderIslands(orderedIslandIds: List<String>) {
        val previous = _state.value.islands
        val reordered = IslandOrderHelper.applyOrder(previous, orderedIslandIds) { it.islandId }
        if (reordered == previous) return
        _state.update { it.copy(islands = reordered) }
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                runCatching { engine.reorderIslands(reordered.map { it.islandId }) }
            }.onFailure { err ->
                _state.update { it.copy(islands = previous, errorMessage = err.message) }
            }
        }
    }

    fun buildWidgetSnapshot(): WidgetSnapshot {
        val ordered = _state.value.islands
        val pinned = ordered.firstOrNull { it.islandId == _state.value.activeIslandId } ?: ordered.firstOrNull()
        val pinnedSummary = pinned?.let { island ->
            WidgetIslandSummary(
                id = island.islandId,
                name = island.name,
                pillText = "${island.recordCount} 条记录",
            )
        }
        val recent = ordered
            .filter { it.islandId != pinned?.islandId }
            .take(WidgetSnapshot.MAX_RECENT_ISLANDS)
            .map { island ->
                WidgetIslandSummary(
                    id = island.islandId,
                    name = island.name,
                    pillText = "${island.recordCount} 条记录",
                )
            }
        return WidgetSnapshot(
            updatedAtMs = System.currentTimeMillis(),
            pinnedIsland = pinnedSummary,
            recentIslands = recent,
        )
    }

    fun selectIsland(islandId: String, viewId: String = "home") {
        val localTheme = HolmThemeSpec.fromJson(
            engine.keyStore.getIslandThemeJson(islandId) ?: engine.keyStore.getGlobalThemeJson(),
        )
        _state.update {
            it.copy(
                showTodaySpace = false,
                activeIslandId = islandId,
                viewState = emptyMap(),
                fieldErrors = emptyMap(),
                themeSpec = localTheme,
                previewThemeSpec = null,
            )
        }
        viewModelScope.launch {
            val coreTheme = withContext(Dispatchers.IO) {
                runCatching { engine.getIslandTheme(islandId).toKotlin() }.getOrNull()
            }
            if (coreTheme != null && _state.value.activeIslandId == islandId) {
                engine.keyStore.saveIslandThemeJson(islandId, coreTheme.toJson())
                _state.update { it.copy(themeSpec = coreTheme) }
            }
        }
        agentSession.attachIsland(islandId)
        loadSnapshot(islandId, RouteEntry(viewId), resetStack = true)
    }

    fun navigateBackView(): Boolean {
        val stack = _state.value.viewStack
        val islandId = _state.value.activeIslandId ?: return false
        if (stack.size <= 1) return false
        val newStack = stack.dropLast(1)
        _state.update { it.copy(viewStack = newStack, fieldErrors = emptyMap()) }
        loadSnapshot(islandId, newStack.last(), resetStack = false)
        return true
    }

    private fun loadSnapshot(islandId: String, route: RouteEntry, resetStack: Boolean) {
        val seq = ++snapshotSeq
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching {
                    engine.loadIslandSnapshot(
                        islandId = islandId,
                        viewId = route.viewId,
                        viewState = _state.value.viewState,
                        routeParams = route.params,
                        snapshotSeq = seq,
                    )
                }
            }
            res.onSuccess { snap ->
                _state.update { st ->
                    st.copy(
                        snapshot = snap,
                        viewStack = if (resetStack) listOf(route) else st.viewStack,
                        viewState = snap.resolvedState,
                    )
                }
            }.onFailure { err ->
                _state.update { it.copy(errorMessage = err.message) }
            }
        }
    }

    fun onStateChange(stateKey: String, value: FfiHolmValue) {
        val islandId = _state.value.activeIslandId ?: return
        val newMap = _state.value.viewState.toMutableMap().apply { put(stateKey, value) }
        _state.update { it.copy(viewState = newMap) }
        loadSnapshot(islandId, _state.value.activeRoute, resetStack = false)
    }

    fun executeAction(
        binding: FfiActionBinding,
        formDraft: Map<String, FfiHolmValue>,
        savedToastFallback: String,
    ) {
        val islandId = _state.value.activeIslandId ?: return
        val route = _state.value.activeRoute
        val seq = ++snapshotSeq
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching {
                    engine.executeAction(
                        islandId = islandId,
                        actionId = binding.action,
                        activeViewId = route.viewId,
                        args = binding.params,
                        formDraft = formDraft,
                        viewState = _state.value.viewState,
                        routeParams = route.params,
                        snapshotSeq = seq,
                    )
                }
            }
            res.onFailure { err ->
                _state.update { it.copy(errorMessage = err.message) }
            }.onSuccess { outcome ->
                var newStack = _state.value.viewStack
                var reloadNeeded = false
                for (nav in outcome.navigation) {
                    when (nav) {
                        is FfiNavigationInstruction.Navigate -> {
                            newStack = newStack + RouteEntry(nav.viewId, nav.params)
                            reloadNeeded = true
                        }
                        FfiNavigationInstruction.Dismiss -> {
                            if (newStack.size > 1) newStack = newStack.dropLast(1)
                            reloadNeeded = true
                        }
                    }
                }

                val toastMsg = outcome.toasts.firstOrNull()?.message
                    ?: if (outcome.mutated && outcome.insertedRecords.isNotEmpty()) savedToastFallback else null
                val undo = if (outcome.insertedRecords.isNotEmpty()) {
                    UndoTicket(
                        islandId = islandId,
                        records = outcome.insertedRecords,
                        message = toastMsg ?: savedToastFallback,
                    )
                } else null

                _state.update { st ->
                    st.copy(
                        viewState = outcome.newState,
                        fieldErrors = outcome.fieldErrors,
                        viewStack = newStack,
                        undoTicket = undo ?: st.undoTicket,
                        bannerMessage = if (undo == null && toastMsg != null) toastMsg else st.bannerMessage,
                        snapshot = if (!reloadNeeded && outcome.resolvedArena != null && st.snapshot != null) {
                            st.snapshot.copy(arena = outcome.resolvedArena!!)
                        } else st.snapshot,
                    )
                }

                if (reloadNeeded || outcome.mutated) {
                    val refreshed = withContext(Dispatchers.IO) {
                        runCatching { engine.listIslands() }.getOrNull()
                    }
                    if (refreshed != null) {
                        _state.update { it.copy(islands = refreshed) }
                    }
                    if (reloadNeeded) {
                        loadSnapshot(islandId, newStack.last(), resetStack = false)
                    }
                }

                // Archipelago cross-island grant prompt & read-only deep-link navigation.
                for (step in outcome.crossIslandOutcomes) {
                    val st = step.status
                    if (st is FfiCrossIslandStepStatus.GrantRequired) {
                        _state.update {
                            it.copy(
                                pendingCrossIslandGrant = PendingCrossIslandGrant(
                                    sourceIslandId = islandId,
                                    targetIslandId = step.targetIslandId,
                                    capability = st.capability,
                                    message = st.message,
                                    note = st.actionId ?: step.targetEntityOrAction,
                                ),
                            )
                        }
                        break
                    }
                }
                outcome.crossIslandNav?.let { nav ->
                    if (_state.value.islands.any { it.islandId == nav.targetIslandId }) {
                        selectIsland(nav.targetIslandId, nav.viewId ?: "home")
                    } else {
                        _state.update { it.copy(bannerMessage = "Target island '${nav.targetIslandId}' not found") }
                    }
                }
            }
        }
    }

    fun undoQuickLog(undoneMessage: String) {
        val ticket = _state.value.undoTicket ?: return
        _state.update { it.copy(undoTicket = null) }
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching {
                    ticket.records.forEach { rec ->
                        engine.deleteRecord(ticket.islandId, rec.entityId, rec.recordId)
                    }
                }
            }
            res.onSuccess {
                _state.update { it.copy(bannerMessage = undoneMessage) }
                refreshIslands(selectIslandId = ticket.islandId)
            }.onFailure { err ->
                _state.update { it.copy(errorMessage = err.message) }
            }
        }
    }

    fun clearUndo() {
        _state.update { it.copy(undoTicket = null) }
    }

    fun requestDeleteIsland(island: FfiIslandSummary) {
        _state.update { it.copy(deleteTargetIsland = island) }
    }

    fun dismissDeleteIsland() {
        _state.update { it.copy(deleteTargetIsland = null) }
    }

    fun confirmDeleteIsland(context: Context? = null) {
        val target = _state.value.deleteTargetIsland ?: return
        _state.update { it.copy(deleteTargetIsland = null) }
        val effectiveContext = context ?: appContext
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching {
                    engine.deleteIsland(target.islandId)
                    // Immediately cancel island-scoped notifications and reconcile against Rust
                    // so deleted-island `holm.rem.routine.*` entries disappear while global ones stay.
                    if (effectiveContext != null) {
                        ReminderScheduler.cancelForIsland(effectiveContext, target.islandId)
                        ReminderScheduler.reconcileFromEngine(effectiveContext, engine)
                    }
                }
            }
            res.onSuccess {
                refreshIslands()
            }.onFailure { err ->
                _state.update { it.copy(errorMessage = err.message) }
            }
        }
    }

    // --- Theme Studio ---
    fun setShowThemeSheet(show: Boolean) {
        _state.update { it.copy(showThemeSheet = show, previewThemeSpec = if (show) it.previewThemeSpec else null) }
    }

    fun previewTheme(spec: HolmThemeSpec) {
        _state.update { it.copy(previewThemeSpec = spec) }
    }

    fun applyTheme(spec: HolmThemeSpec) {
        val json = spec.toJson()
        val activeId = _state.value.activeIslandId
        _state.update {
            it.copy(
                themeSpec = spec,
                previewThemeSpec = null,
                showThemeSheet = false,
            )
        }
        viewModelScope.launch {
            if (activeId != null) {
                val res = withContext(Dispatchers.IO) {
                    runCatching { engine.setIslandTheme(activeId, spec.toFfi()) }
                }
                res.onFailure { err ->
                    _state.update { it.copy(errorMessage = err.message) }
                }
                engine.keyStore.saveIslandThemeJson(activeId, json)
            } else {
                engine.keyStore.saveGlobalThemeJson(json)
            }
        }
    }

    // --- Archipelago Grant Prompt ---
    fun allowPendingCrossIslandGrant() {
        val req = _state.value.pendingCrossIslandGrant ?: return
        _state.update { it.copy(pendingCrossIslandGrant = null) }
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching {
                    engine.setCrossIslandGrant(
                        sourceIslandId = req.sourceIslandId,
                        targetIslandId = req.targetIslandId,
                        capability = req.capability,
                        enabled = true,
                        note = req.note,
                    )
                }
            }
            res.onSuccess {
                _state.update { it.copy(bannerMessage = "Cross-island permission granted") }
            }.onFailure { err ->
                _state.update { it.copy(errorMessage = err.message) }
            }
        }
    }

    fun dismissPendingCrossIslandGrant() {
        _state.update { it.copy(pendingCrossIslandGrant = null) }
    }

    // --- Shaper ---
    fun openShaper(initialPrompt: String = "") {
        _state.update { it.copy(showShaperSheet = true, shaperInitialPrompt = initialPrompt) }
    }

    fun closeShaper() {
        agentSession.consumeShaperHandoff()
        _state.update { it.copy(showShaperSheet = false, shaperInitialPrompt = "") }
    }

    fun commitShaperPreview() {
        viewModelScope.launch {
            runCatching { shaperController.commitPreview() }
                .onSuccess { islandId ->
                    _state.update { it.copy(showShaperSheet = false, shaperInitialPrompt = "") }
                    if (islandId != null) refreshIslands(selectIslandId = islandId)
                }
                .onFailure { err ->
                    _state.update { it.copy(errorMessage = err.message) }
                }
        }
    }

    /** Commits a pending `HolmAgentCore` sandbox preview (theme/layout/patch/create/rollback) (P1-6). */
    fun commitAgentSandboxPreview(previewId: String) {
        viewModelScope.launch {
            runCatching {
                withContext(Dispatchers.IO) {
                    engine.confirmAgentSandboxPreview(previewId, System.currentTimeMillis())
                }
            }.onSuccess { committed ->
                agentSession.clearSandboxPreview()
                _state.update { it.copy(showShaperSheet = false, shaperInitialPrompt = "") }
                refreshIslands(selectIslandId = committed.islandId)
            }.onFailure { err ->
                _state.update { it.copy(errorMessage = err.message) }
            }
        }
    }

    /** Discards a pending `HolmAgentCore` sandbox preview without mutating SQLite (P1-6). */
    fun discardAgentSandboxPreview(previewId: String) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                runCatching { engine.discardAgentSandboxPreview(previewId) }
            }
            agentSession.clearSandboxPreview()
            _state.update { it.copy(showShaperSheet = false, shaperInitialPrompt = "") }
        }
    }

    // --- Model Hub ---
    fun setShowModelSheet(show: Boolean) = _state.update { it.copy(showModelSheet = show) }

    fun saveLlmConfig(config: LlmConfig) {
        engine.keyStore.saveLlmConfig(config)
    }

    // --- Sync ---
    fun setShowSyncSheet(show: Boolean) = _state.update { it.copy(showSyncSheet = show) }

    // --- Reminders ---
    fun setShowRemindersSheet(show: Boolean) = _state.update { it.copy(showRemindersSheet = show) }

    // --- Time Machine ---
    fun openHistorySheet() {
        val id = _state.value.activeIslandId ?: return
        viewModelScope.launch {
            val revs = withContext(Dispatchers.IO) {
                runCatching { engine.listRevisions(id) }.getOrDefault(emptyList())
            }
            _state.update { it.copy(revisions = revs, showHistorySheet = true) }
        }
    }

    fun closeHistorySheet() = _state.update { it.copy(showHistorySheet = false) }

    fun rollbackTo(targetRevId: String, toastMessage: String) {
        val id = _state.value.activeIslandId ?: return
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                runCatching { engine.rollbackToRevision(id, targetRevId) }
            }.onSuccess {
                _state.update { it.copy(showHistorySheet = false, bannerMessage = toastMessage) }
                refreshIslands(selectIslandId = id)
            }.onFailure { err ->
                _state.update { it.copy(errorMessage = err.message) }
            }
        }
    }

    // --- Import / Export ---
    fun previewImportContent(content: String) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                runCatching { engine.previewImportIslandFile(content) }
            }.onSuccess { preview ->
                _state.update { it.copy(pendingImport = PendingImportFile(content, preview)) }
            }.onFailure { err ->
                _state.update { it.copy(errorMessage = err.message) }
            }
        }
    }

    fun dismissImportPreview() = _state.update { it.copy(pendingImport = null) }

    fun commitImportPreview(successMessageFormat: String) {
        val pending = _state.value.pendingImport ?: return
        _state.update { it.copy(pendingImport = null) }
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                runCatching { engine.commitImportIslandFile(pending.content) }
            }.onSuccess { summary ->
                _state.update { it.copy(bannerMessage = String.format(successMessageFormat, summary.name)) }
                refreshIslands(selectIslandId = summary.islandId)
            }.onFailure { err ->
                _state.update { it.copy(errorMessage = err.message) }
            }
        }
    }

    suspend fun buildExportHtml(context: Context, mode: FfiHtmlExportMode): Pair<String, String>? {
        val id = _state.value.activeIslandId ?: return null
        val locale = if (isChineseLocale(context)) "zh-CN" else "en"
        return withContext(Dispatchers.IO) {
            runCatching {
                val res = engine.exportIslandHtml(id, mode, locale)
                res.suggestedFileName to res.htmlContent
            }.onFailure { err ->
                _state.update { it.copy(errorMessage = err.message) }
            }.getOrNull()
        }
    }

    suspend fun buildExportPackageJson(): Pair<String, String>? {
        val id = _state.value.activeIslandId ?: return null
        return withContext(Dispatchers.IO) {
            runCatching {
                val json = engine.exportIslandPackageJson(id)
                "$id.holm.json" to json
            }.onFailure { err ->
                _state.update { it.copy(errorMessage = err.message) }
            }.getOrNull()
        }
    }

    // --- QR & Deep Links ---
    fun setShowQrScanner(show: Boolean) = _state.update { it.copy(showQrScanner = show) }

    fun handleIncomingLink(raw: String) {
        if (raw.trim().equals("holm://routines", ignoreCase = true)) {
            openRoutineInbox()
            return
        }
        when (val link = DeepLinkParser.parse(raw)) {
            is HolmDeepLink.OpenIsland -> {
                val targetId = if (link.islandId == "home") {
                    _state.value.activeIslandId ?: _state.value.islands.firstOrNull()?.islandId
                } else {
                    link.islandId.takeIf { id -> _state.value.islands.any { it.islandId == id } }
                }
                if (targetId != null) {
                    selectIsland(targetId, link.viewId ?: "home")
                    if (link.isQuickLog) {
                        val notice = link.quickNote?.takeIf { it.isNotBlank() }?.let { "快速记录：$it" } ?: "已打开快速记录"
                        _state.update { it.copy(bannerMessage = notice) }
                    }
                } else {
                    _state.update { it.copy(bannerMessage = "Island '${link.islandId}' not found locally") }
                }
            }
            is HolmDeepLink.GalleryTemplate, is HolmDeepLink.BlueprintPayload -> {
                previewBlueprintLink(raw)
            }
            is HolmDeepLink.SyncPairing -> {
                viewModelScope.launch {
                    withContext(Dispatchers.IO) {
                        runCatching { engine.importSyncKeyMaterial(link.rawUri) }
                    }.onSuccess { bundle ->
                        _state.update {
                            it.copy(bannerMessage = "Pairing key imported (${bundle.keyFingerprintHex.take(12)})")
                        }
                    }.onFailure { err ->
                        _state.update { it.copy(errorMessage = err.message) }
                    }
                }
            }
            is HolmDeepLink.Unknown -> {
                _state.update { it.copy(errorMessage = "Unsupported link or QR payload") }
            }
        }
    }

    fun previewBlueprintLink(payload: String) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                runCatching { engine.previewImportBlueprint(payload) }
            }.onSuccess { preview ->
                _state.update { it.copy(pendingBlueprintClone = PendingBlueprintClone(payload, preview)) }
            }.onFailure { err ->
                _state.update { it.copy(errorMessage = err.message) }
            }
        }
    }

    fun dismissBlueprintClone() = _state.update { it.copy(pendingBlueprintClone = null) }

    fun commitBlueprintClone() {
        val pending = _state.value.pendingBlueprintClone ?: return
        _state.update { it.copy(pendingBlueprintClone = null) }
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                runCatching { engine.commitImportBlueprint(pending.payload) }
            }.onSuccess { summary ->
                _state.update { it.copy(bannerMessage = "Cloned '${summary.name}'") }
                refreshIslands(selectIslandId = summary.islandId)
            }.onFailure { err ->
                _state.update { it.copy(errorMessage = err.message) }
            }
        }
    }

    fun showBanner(message: String) = _state.update { it.copy(bannerMessage = message) }
    fun clearMessages() = _state.update { it.copy(bannerMessage = null, errorMessage = null, pendingDeepLinkNotice = null) }

    // --- v0.5.0 Stage-2 Sheet & Action Helpers ---

    fun setShowDataToIslandSheet(show: Boolean) = _state.update { it.copy(showDataToIslandSheet = show) }
    fun setShowMarkdownSyncSheet(show: Boolean) = _state.update { it.copy(showMarkdownSyncSheet = show) }
    fun toggleLayoutEditing() = _state.update { it.copy(isEditingLayout = !it.isEditingLayout, layoutErrorMessage = null) }
    fun clearLayoutError() = _state.update { it.copy(layoutErrorMessage = null) }
    fun dismissLayoutUndo() = _state.update { it.copy(layoutUndoPrevRevId = null, layoutUndoIslandId = null, layoutUndoMessage = null) }

    fun applyLayoutTweakAction(action: DirectLayoutTweakAction, isChinese: Boolean) {
        val islandId = _state.value.activeIslandId ?: return
        val viewId = _state.value.activeRoute.viewId
        val kind = when (action) {
            is DirectLayoutTweakAction.MoveUp -> FfiLayoutTweakKind.MoveNodeUp(action.nodeId)
            is DirectLayoutTweakAction.MoveDown -> FfiLayoutTweakKind.MoveNodeDown(action.nodeId)
            is DirectLayoutTweakAction.SetPageLayout -> FfiLayoutTweakKind.SetPageLayout(
                when (action.layout) {
                    LayoutPageMode.SINGLE_COLUMN -> FfiDesktopLayoutMode.SINGLE_COLUMN
                    LayoutPageMode.TWO_COLUMN -> FfiDesktopLayoutMode.TWO_COLUMN
                    LayoutPageMode.SPLIT -> FfiDesktopLayoutMode.SPLIT
                },
            )
            is DirectLayoutTweakAction.SetNodeColumn -> FfiLayoutTweakKind.SetNodeColumn(
                action.nodeId,
                when (action.column) {
                    LayoutColumnPlacement.LEFT -> FfiDesktopColumnChoice.LEFT
                    LayoutColumnPlacement.RIGHT -> FfiDesktopColumnChoice.RIGHT
                    LayoutColumnPlacement.FULL -> FfiDesktopColumnChoice.FULL
                },
            )
            is DirectLayoutTweakAction.RenameNode -> FfiLayoutTweakKind.RenameNode(action.nodeId, action.newTitle)
            is DirectLayoutTweakAction.RemoveNode -> FfiLayoutTweakKind.RemoveNode(action.nodeId)
            is DirectLayoutTweakAction.SetGridColumns -> FfiLayoutTweakKind.SetGridColumns(action.nodeId, action.columns.toUByte())
            is DirectLayoutTweakAction.SetChartType -> FfiLayoutTweakKind.SetChartType(
                action.nodeId,
                when (action.chartType) {
                    LayoutChartKind.BAR -> FfiChartTypeChoice.BAR
                    LayoutChartKind.HORIZONTAL_BAR -> FfiChartTypeChoice.HORIZONTAL_BAR
                    LayoutChartKind.LINE -> FfiChartTypeChoice.LINE
                    LayoutChartKind.AREA -> FfiChartTypeChoice.AREA
                    LayoutChartKind.PIE -> FfiChartTypeChoice.PIE
                },
            )
        }
        viewModelScope.launch {
            val tz = java.util.TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 1000
            val res = withContext(Dispatchers.IO) {
                runCatching {
                    engine.applyLayoutTweak(
                        FfiLayoutTweakRequest(
                            islandId = islandId,
                            viewId = viewId,
                            tweak = kind,
                            nowMs = System.currentTimeMillis(),
                            tzOffsetSecs = tz,
                        ),
                    )
                }
            }
            res.onSuccess { outcome ->
                _state.update {
                    it.copy(
                        layoutErrorMessage = null,
                        layoutUndoPrevRevId = outcome.previousRevId,
                        layoutUndoIslandId = islandId,
                        layoutUndoMessage = if (isChinese) outcome.summaryZh else outcome.summaryEn,
                    )
                }
                refreshIslands(selectIslandId = islandId)
            }.onFailure { err ->
                _state.update { it.copy(layoutErrorMessage = err.message ?: "无法应用布局调整") }
            }
        }
    }

    fun undoLayoutTweak() {
        val islandId = _state.value.layoutUndoIslandId ?: return
        val prevRevId = _state.value.layoutUndoPrevRevId ?: return
        dismissLayoutUndo()
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching { engine.rollbackToRevision(islandId, prevRevId) }
            }
            res.onSuccess {
                refreshIslands(selectIslandId = islandId)
            }.onFailure { err ->
                _state.update { it.copy(errorMessage = err.message) }
            }
        }
    }

    fun openEvolutionSheet() {
        val islandId = _state.value.activeIslandId ?: return
        _state.update { it.copy(showEvolutionSheet = true, evolutionErrorMessage = null) }
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching { engine.listEvolutionFrames(islandId) }
            }
            res.onSuccess { frames ->
                _state.update { it.copy(evolutionFrames = frames) }
            }.onFailure { err ->
                _state.update { it.copy(evolutionErrorMessage = err.message) }
            }
        }
    }

    fun closeEvolutionSheet() = _state.update { it.copy(showEvolutionSheet = false) }

    fun forkIslandFromEvolution(revId: String, newName: String, copyRecords: Boolean) {
        val sourceId = _state.value.activeIslandId ?: return
        _state.update { it.copy(showEvolutionSheet = false) }
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching {
                    engine.forkIslandFromRevision(
                        FfiForkIslandRequest(
                            sourceIslandId = sourceId,
                            targetRevId = revId,
                            newIslandName = newName.takeIf { it.isNotBlank() },
                            copyRecords = copyRecords,
                            nowMs = System.currentTimeMillis(),
                        ),
                    )
                }
            }
            res.onSuccess { forked ->
                _state.update { it.copy(bannerMessage = forked.newIslandName) }
                refreshIslands(selectIslandId = forked.newIslandId)
            }.onFailure { err ->
                _state.update { it.copy(errorMessage = err.message) }
            }
        }
    }

    fun openThemePackSheet() {
        _state.update { it.copy(showThemePackSheet = true) }
        refreshThemePacks()
    }

    fun closeThemePackSheet() = _state.update { it.copy(showThemePackSheet = false) }

    fun refreshThemePacks() {
        viewModelScope.launch {
            val packs = withContext(Dispatchers.IO) {
                runCatching { engine.listThemePacks() }.getOrElse { emptyList() }
            }
            _state.update { it.copy(themePacks = packs) }
        }
    }

    fun deleteThemePackById(packId: String) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                runCatching { engine.deleteThemePack(packId) }
            }
            refreshThemePacks()
        }
    }

    fun applyThemePackById(packId: String) {
        val islandId = _state.value.activeIslandId ?: return
        _state.update { it.copy(showThemePackSheet = false) }
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching { engine.applyThemePackToIsland(islandId, packId) }
            }
            res.onSuccess { refreshIslands(selectIslandId = islandId) }
                .onFailure { err -> _state.update { it.copy(errorMessage = err.message) } }
        }
    }

    fun clearAppliedThemePack() {
        val islandId = _state.value.activeIslandId ?: return
        _state.update { it.copy(showThemePackSheet = false) }
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching { engine.clearIslandThemePack(islandId) }
            }
            res.onSuccess { refreshIslands(selectIslandId = islandId) }
                .onFailure { err -> _state.update { it.copy(errorMessage = err.message) } }
        }
    }

    // --- v0.6.0 Today Space, Read-Only Routine Briefings, Reminder Reconcile & Procedural Cover ---

    fun reconcileReminders(context: Context? = appContext) {
        val ctx = context?.applicationContext ?: return
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                runCatching { ReminderScheduler.reconcileFromEngine(ctx, engine) }
            }
        }
    }

    fun setShowTodaySpace(show: Boolean) {
        _state.update { it.copy(showTodaySpace = show) }
        if (show) {
            refreshTodaySpace(_state.value.islands)
            refreshRoutinesAndInbox()
        }
    }

    fun refreshTodaySpace(islandList: List<FfiIslandSummary> = _state.value.islands) {
        viewModelScope.launch {
            _state.update { st -> st.copy(todaySpaceState = st.todaySpaceState.copy(loading = true)) }
            val next = withContext(Dispatchers.IO) {
                runCatching {
                    val storedPins = engine.listTodaySpacePins().map { TodaySpacePinItem.fromFfi(it) }
                    val (visiblePins, usingRecs) = TodaySpaceLayoutHelper.resolveVisiblePins(
                        allIslands = islandList,
                        storedPins = storedPins,
                        allowRecommendations = allowTodayRecommendations,
                    )
                    val byId = islandList.associateBy { it.islandId }
                    val tiles = visiblePins.mapNotNull { pin ->
                        val summary = byId[pin.islandId] ?: return@mapNotNull null
                        val themeSpec = runCatching { engine.getIslandTheme(summary.islandId).toKotlin() }
                            .getOrNull() ?: HolmThemeSpec()
                        val metricCard = runCatching {
                            engine.loadIslandSnapshot(islandId = summary.islandId, viewId = "home")
                                .arena.nodes
                                .firstNotNullOfOrNull { node -> node.kind as? uniffi.holm_ffi.FfiFlatNodeKind.MetricCard }
                        }.getOrNull()
                        TodayIslandTileData(
                            summary = summary,
                            pin = pin,
                            themeStyle = themeSpec.style,
                            accentHex = themeSpec.accent ?: summary.accent,
                            metricLabel = metricCard?.label,
                            metricValue = metricCard?.value,
                            progressRatio = null,
                            isRecommended = usingRecs,
                        )
                    }
                    val todos = runCatching { engine.listAgentTodos(statusFilter = "open", limit = 20u) }
                        .getOrDefault(emptyList())
                    val unreadRuns = runCatching {
                        engine.listAgentRoutineRuns(status = "unread", limit = 20u)
                            .map { AgentRoutineRunItem.fromFfi(it) }
                    }.getOrDefault(emptyList())
                    TodaySpaceUiState(
                        tiles = tiles,
                        explicitPins = storedPins.filter { it.islandId in byId.keys },
                        isUsingRecommendations = usingRecs,
                        todayTodos = todos,
                        unreadRuns = unreadRuns,
                        loading = false,
                        errorMessage = null,
                    )
                }.getOrElse { err ->
                    _state.value.todaySpaceState.copy(loading = false, errorMessage = err.message)
                }
            }
            _state.update { it.copy(todaySpaceState = next) }
        }
    }

    fun toggleTodaySpacePin(islandId: String, currentlyPinned: Boolean) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                runCatching {
                    if (currentlyPinned) {
                        engine.removeTodaySpacePin(islandId)
                        allowTodayRecommendations = false
                    } else {
                        val existing = engine.listTodaySpacePins()
                        if (existing.size < TodaySpaceLayoutHelper.MAX_PINNED_ISLANDS) {
                            engine.upsertTodaySpacePin(
                                islandId = islandId,
                                sortOrder = existing.size.toLong(),
                                tileSpan = "1",
                                showLiveVector = true,
                            )
                            allowTodayRecommendations = true
                        }
                    }
                }
            }
            refreshTodaySpace(_state.value.islands)
        }
    }

    fun updateTodaySpaceTileSpan(islandId: String, tileSpan: String) {
        val safeSpan = if (tileSpan == "full" || tileSpan == "2") tileSpan else "1"
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                runCatching {
                    val existing = engine.listTodaySpacePins().firstOrNull { it.islandId == islandId }
                    engine.upsertTodaySpacePin(
                        islandId = islandId,
                        sortOrder = existing?.sortOrder ?: 0L,
                        tileSpan = safeSpan,
                        showLiveVector = existing?.showLiveVector ?: true,
                    )
                }
            }
            refreshTodaySpace(_state.value.islands)
        }
    }

    fun completeTodayTodo(todoId: String) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                runCatching { engine.updateAgentTodoStatus(todoId, "done") }
            }
            refreshTodaySpace(_state.value.islands)
        }
    }

    fun openRoutineInbox() {
        _state.update { it.copy(showRoutineInboxSheet = true) }
        refreshRoutinesAndInbox()
    }

    fun closeRoutineInbox() {
        _state.update { it.copy(showRoutineInboxSheet = false) }
    }

    fun refreshRoutinesAndInbox() {
        viewModelScope.launch {
            val (routines, runs) = withContext(Dispatchers.IO) {
                val r = runCatching {
                    engine.listAgentRoutines(islandId = null, enabledOnly = false)
                        .map { AgentRoutineItem.fromFfi(it) }
                }.getOrDefault(emptyList())
                val inbox = runCatching {
                    engine.listAgentRoutineRuns(status = null, limit = 50u)
                        .map { AgentRoutineRunItem.fromFfi(it) }
                }.getOrDefault(emptyList())
                r to inbox
            }
            _state.update { st ->
                st.copy(
                    routines = routines,
                    routineRuns = runs,
                    todaySpaceState = st.todaySpaceState.copy(unreadRuns = runs.filter { it.isUnread }),
                )
            }
        }
    }

    fun upsertRoutine(input: uniffi.holm_ffi.FfiUpsertAgentRoutineInput, context: Context? = appContext) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                runCatching { engine.upsertAgentRoutine(input) }
                context?.applicationContext?.let { ctx ->
                    runCatching { ReminderScheduler.reconcileFromEngine(ctx, engine) }
                }
            }
            refreshRoutinesAndInbox()
        }
    }

    fun toggleRoutineEnabled(routineId: String, enabled: Boolean, context: Context? = appContext) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                runCatching { engine.setAgentRoutineEnabled(routineId, enabled) }
                context?.applicationContext?.let { ctx ->
                    runCatching { ReminderScheduler.reconcileFromEngine(ctx, engine) }
                }
            }
            refreshRoutinesAndInbox()
        }
    }

    fun deleteRoutine(routineId: String, context: Context? = appContext) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                runCatching { engine.deleteAgentRoutine(routineId) }
                context?.applicationContext?.let { ctx ->
                    runCatching { ReminderScheduler.reconcileFromEngine(ctx, engine) }
                }
            }
            refreshRoutinesAndInbox()
        }
    }

    fun updateRoutineRunStatus(runId: String, status: String) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                runCatching { engine.updateAgentRoutineRunStatus(runId, status) }
            }
            refreshRoutinesAndInbox()
        }
    }

    fun convertRoutineRunToTodo(run: AgentRoutineRunItem, isChinese: Boolean) {
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching {
                    engine.createAgentTodo(
                        title = run.title,
                        note = run.summaryMarkdown.take(180),
                        islandId = run.islandId,
                    )
                    engine.updateAgentRoutineRunStatus(run.runId, "pinned")
                }
            }
            res.onSuccess {
                _state.update {
                    it.copy(
                        bannerMessage = if (isChinese) "已转为待办" else "Added to to-dos",
                    )
                }
                refreshRoutinesAndInbox()
                refreshTodaySpace(_state.value.islands)
            }.onFailure { err ->
                _state.update { it.copy(errorMessage = err.message) }
            }
        }
    }

    fun previewRoutineRunEdit(run: AgentRoutineRunItem) {
        _state.update { it.copy(showRoutineInboxSheet = false) }
        agentSession.triggerRoutineBriefingPreview(run)
    }

    fun pinMiniWidgetFromInbox(payload: MiniWidgetPayload) {
        _state.update { it.copy(showRoutineInboxSheet = false) }
        agentSession.pinMiniWidget(payload)
    }

    fun generateAndSaveProceduralCover(island: FfiIslandSummary, isDark: Boolean, isChinese: Boolean) {
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                runCatching {
                    val themeSpec = runCatching { engine.getIslandTheme(island.islandId).toKotlin() }
                        .getOrNull() ?: HolmThemeSpec()
                    val generated = LocalVisualGenerator.generateProceduralCover(
                        title = island.name,
                        themeStyle = themeSpec.style,
                        accentHex = themeSpec.accent ?: island.accent,
                        iconName = island.icon,
                        isDark = isDark,
                    )
                    LocalVisualGenerator.saveCoverToEngine(engine, island.islandId, generated).getOrThrow()
                }
            }
            res.onSuccess {
                _state.update {
                    it.copy(
                        bannerMessage = if (isChinese) "已为「${island.name}」生成本地封面" else "Generated local cover for \"${island.name}\"",
                    )
                }
            }.onFailure { err ->
                _state.update { it.copy(errorMessage = err.message) }
            }
        }
    }

    fun requestTier2CoverConfirm(island: FfiIslandSummary, visualKeywords: String, isChinese: Boolean) {
        viewModelScope.launch {
            val themeSpec = withContext(Dispatchers.IO) {
                runCatching { engine.getIslandTheme(island.islandId).toKotlin() }
                    .getOrNull() ?: HolmThemeSpec()
            }
            val prompt = LocalVisualGenerator.buildSanitizedTier2Prompt(
                islandTitle = island.name,
                themeStyle = themeSpec.style,
                visualKeywords = visualKeywords,
                isChinese = isChinese,
            )
            _state.update {
                it.copy(
                    pendingTier2CoverRequest = Tier2ImageGenRequest(
                        islandId = island.islandId,
                        islandTitle = island.name,
                        themeStyle = themeSpec.style,
                        visualKeywords = visualKeywords,
                        sanitizedPrompt = prompt,
                    ),
                )
            }
        }
    }

    fun dismissTier2CoverConfirm() {
        _state.update { it.copy(pendingTier2CoverRequest = null) }
    }

    private fun isChineseLocale(context: Context): Boolean {
        val cfg: Configuration = context.resources.configuration
        return cfg.locales[0]?.language?.startsWith("zh") == true
    }

    class Factory(
        private val engine: HolmAndroidEngine,
        private val llmClient: LlmHttpClient,
        private val shaperController: ShaperController,
        private val syncCoordinator: SyncCoordinator,
    ) : ViewModelProvider.Factory {
        @Suppress("UNCHECKED_CAST")
        override fun <T : ViewModel> create(modelClass: Class<T>): T =
            HolmViewModel(engine, llmClient, shaperController, syncCoordinator) as T
    }
}
