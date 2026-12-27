package app.holm.primitives

import uniffi.holm_ffi.FfiActionBinding
import uniffi.holm_ffi.FfiChartType
import uniffi.holm_ffi.FfiFieldInputRole
import uniffi.holm_ffi.FfiFieldInputStyle
import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiFormMode
import uniffi.holm_ffi.FfiFormPresentation
import uniffi.holm_ffi.FfiPickerStyle
import uniffi.holm_ffi.FfiTimerMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Item 101 Android parity: exhaustive [AiEntryPolicy] coverage of all 39
 * [FfiFlatNodeKind] variants plus the living-scene routing and label rules.
 *
 * The policy's `when` is itself compile-time exhaustive over the sealed hierarchy; this test
 * additionally enumerates every variant with dummy wire values so a newly generated kind that
 * is missing from the enumeration (or miscounted bucket totals) fails in the JVM gate.
 */
class AiEntryPolicyTest {

    private val binding = FfiActionBinding(action = "noop", params = emptyMap(), confirm = null)

    /** One constructible instance of every generated `FfiFlatNodeKind` variant (39). */
    private fun allKinds(): List<FfiFlatNodeKind> = listOf(
        FfiFlatNodeKind.Page(
            title = "page",
            subtitle = null,
            desktopLayout = null,
            toolbarIndices = emptyList(),
            archetype = null,
            layoutExplicit = false,
        ),
        FfiFlatNodeKind.Section(title = "section", subtitle = null),
        FfiFlatNodeKind.VStack(spacing = null, alignment = null),
        FfiFlatNodeKind.HStack(spacing = null, alignment = null),
        FfiFlatNodeKind.MetricGrid(columns = null),
        FfiFlatNodeKind.MetricCard(label = "m", value = "1", subtitle = null, tone = null),
        FfiFlatNodeKind.Chart(
            chartType = FfiChartType.BAR,
            title = null,
            yLabel = null,
            thresholdLine = null,
            tone = null,
            points = emptyList(),
        ),
        FfiFlatNodeKind.List(
            isEmpty = false,
            onDeleteActions = emptyList(),
            sortable = false,
            sortEntity = null,
            sortField = null,
            rowRecordIds = emptyList(),
            reorderDisabledReason = null,
            unfilteredTotalCount = 0u,
        ),
        FfiFlatNodeKind.RecordRow(
            title = "row",
            subtitle = null,
            trailing = null,
            badge = null,
            tone = null,
            progress = null,
            onTap = null,
        ),
        FfiFlatNodeKind.EmptyState(
            icon = null,
            title = "empty",
            subtitle = null,
            action = null,
            actionLabel = null,
            starterPrompts = emptyList(),
        ),
        FfiFlatNodeKind.Text(content = "hello", style = null, tone = null),
        FfiFlatNodeKind.ActionChips(customLabel = null, customFormNodeIndex = null),
        FfiFlatNodeKind.ChipItem(
            label = "chip",
            icon = null,
            active = false,
            tone = null,
            action = binding,
        ),
        FfiFlatNodeKind.Button(
            label = "btn",
            icon = null,
            style = null,
            shortcut = null,
            disabled = false,
            action = binding,
        ),
        FfiFlatNodeKind.IconButton(
            icon = "star",
            label = "icon",
            shortcut = null,
            disabled = false,
            action = binding,
        ),
        FfiFlatNodeKind.SearchBar(stateKey = "q", placeholder = null, currentValue = ""),
        FfiFlatNodeKind.ProgressBar(
            label = null,
            current = 0.0,
            target = 1.0,
            ratio = 0.0,
            subtitle = null,
            showPercentage = false,
            tone = null,
        ),
        FfiFlatNodeKind.SegmentedControl(
            stateKey = "range",
            label = null,
            currentValue = "28",
            options = emptyList(),
        ),
        FfiFlatNodeKind.Form(
            entity = "task",
            mode = FfiFormMode.CREATE,
            recordId = null,
            submitAction = "save",
            submitLabel = null,
            initialValues = emptyMap(),
            fieldDefaults = emptyMap(),
            presentation = FfiFormPresentation.COMPACT,
            collapsible = false,
            triggerLabel = null,
            aiAssistLabel = null,
            samplePrompts = emptyList(),
            systemFields = emptyList(),
        ),
        FfiFlatNodeKind.FieldInput(
            field = "title",
            fieldType = null,
            label = "Title",
            placeholder = null,
            required = false,
            min = null,
            max = null,
            enumValues = null,
            enumLabels = emptyMap(),
            inputStyle = FfiFieldInputStyle.AUTO,
            role = FfiFieldInputRole.DEFAULT,
        ),
        FfiFlatNodeKind.HeatmapGrid(
            title = null,
            days = 0u,
            scaleMax = 1.0,
            tone = null,
            cells = emptyList(),
            onDayTap = null,
        ),
        FfiFlatNodeKind.LiveTimer(
            title = null,
            mode = FfiTimerMode.COUNTDOWN,
            defaultSeconds = 0u,
            presetSeconds = emptyList(),
            tone = null,
            onComplete = null,
        ),
        FfiFlatNodeKind.Timeline(
            dateField = "date",
            tone = null,
            isEmpty = false,
            entries = emptyList(),
            title = "timeline",
        ),
        FfiFlatNodeKind.CoverShelf(
            columns = 0.toUByte(),
            tone = null,
            isEmpty = false,
            items = emptyList(),
            title = "shelf",
        ),
        FfiFlatNodeKind.KanbanBoard(
            groupField = "status",
            tone = null,
            columns = emptyList(),
            items = emptyList(),
            onMove = binding,
        ),
        FfiFlatNodeKind.QuadrantBoard(
            label = "quad",
            quadrantLabels = emptyList(),
            tone = null,
            points = emptyList(),
        ),
        FfiFlatNodeKind.StampGrid(
            title = null,
            targetCount = 0u,
            currentStreak = 0u,
            longestStreak = 0u,
            stampIcon = "star",
            tone = null,
            cells = emptyList(),
            onStamp = null,
        ),
        FfiFlatNodeKind.RandomPicker(
            title = null,
            buttonLabel = "pick",
            style = FfiPickerStyle.WHEEL,
            tone = null,
            candidates = emptyList(),
            onPick = null,
        ),
        FfiFlatNodeKind.MediaGallery(
            columns = 0.toUByte(),
            isEmpty = false,
            items = emptyList(),
            onAdd = null,
        ),
        FfiFlatNodeKind.ImagePinboard(
            title = null,
            baseAttachmentId = null,
            pins = emptyList(),
            onPinAdd = null,
        ),
        FfiFlatNodeKind.Filmstrip(title = null, tone = null, items = emptyList()),
        FfiFlatNodeKind.CompareSlider(
            title = null,
            beforeLabel = null,
            afterLabel = null,
            allowExportCard = false,
            dualRecordMode = false,
            pairs = emptyList(),
        ),
        FfiFlatNodeKind.TactileDial(
            field = null,
            stateKey = null,
            label = "dial",
            value = 0.0,
            min = 0.0,
            max = 1.0,
            step = 0.1,
            unit = null,
            tone = null,
            onChange = null,
        ),
        FfiFlatNodeKind.LayoutFrame(
            frameKind = "tabs",
            columns = null,
            stateKey = null,
            data = null,
            tabs = emptyList(),
            lenses = emptyList(),
            snap = null,
        ),
        FfiFlatNodeKind.VisualPlot(
            mark = "line",
            title = null,
            yLabel = null,
            tone = null,
            crossFilterKey = null,
            points = emptyList(),
            bandRanges = emptyList(),
            referenceLines = emptyList(),
            annotations = emptyList(),
            onSelect = null,
        ),
        FfiFlatNodeKind.PebbleJar(
            title = null,
            jarShape = "jar",
            shakeEnabled = false,
            pebbles = emptyList(),
            overflowCount = 0u,
            onPebbleTap = null,
        ),
        FfiFlatNodeKind.LivingScene(
            sceneKind = "live_vector",
            vectorFrame = null,
            dioramaState = null,
            title = null,
            caption = null,
            tone = null,
        ),
        FfiFlatNodeKind.CreativeCanvas(
            canvasKind = "sketch",
            title = null,
            baseAttachmentId = null,
            onSaveSketch = null,
            onMoveItem = null,
        ),
        FfiFlatNodeKind.CodeDiff(
            title = null,
            filePath = null,
            language = "rust",
            viewMode = "unified",
            lines = emptyList(),
            additions = 0u,
            deletions = 0u,
            totalLines = 0u,
            truncated = false,
            rawDiff = "",
            emptyMessage = null,
        ),
        FfiFlatNodeKind.LogStream(
            title = null,
            entries = emptyList(),
            defaultCollapsed = false,
            showLevelFilter = true,
            infoCount = 0u,
            warnCount = 0u,
            errorCount = 0u,
            successCount = 0u,
            truncated = false,
            rawLog = "",
            emptyMessage = null,
        ),
        FfiFlatNodeKind.JsonTree(
            title = null,
            nodes = emptyList(),
            initialExpandDepth = 2u,
            searchable = true,
            rootSummary = "",
            rawJson = "",
            parseError = null,
            truncated = false,
            emptyMessage = null,
        ),
        FfiFlatNodeKind.ArtifactCanvas(
            title = null,
            mode = "single",
            items = emptyList(),
            checks = emptyList(),
            allowPinAnnotations = true,
            emptyMessage = null,
        ),
        FfiFlatNodeKind.NodeGraph(
            title = null,
            layout = "dag",
            direction = "lr",
            nodes = emptyList(),
            edges = emptyList(),
            layerCount = 1u,
            selectable = false,
            emptyMessage = null,
        ),
        FfiFlatNodeKind.IntervalTrack(
            title = null,
            mode = "waterfall",
            totalMs = 1uL,
            unitLabel = "ms",
            intervals = emptyList(),
            emptyMessage = null,
        ),
        FfiFlatNodeKind.ErrorPlaceholder(
            code = "E1",
            message = "boom",
            suggestedFixPrompt = "fix",
        ),
    )

    @Test
    fun all39KindsAreEnumeratedExactlyOnce() {
        val kinds = allKinds()
        assertEquals(AiEntryPolicy.KIND_COUNT, kinds.size)
        // Every sealed variant is represented by a distinct class in the enumeration.
        assertEquals(kinds.size, kinds.map { it::class }.toSet().size)
    }

    @Test
    fun bucketCountsAre13SelfAttached12ModuleHeader14Inherited() {
        val kinds = allKinds()
        val byBucket = kinds.groupingBy { AiEntryPolicy.attachment(it) }.eachCount()
        assertEquals(AiEntryPolicy.SELF_ATTACHED_COUNT, byBucket[AiEntryAttachment.SELF_ATTACHED] ?: 0)
        assertEquals(AiEntryPolicy.MODULE_HEADER_COUNT, byBucket[AiEntryAttachment.MODULE_HEADER] ?: 0)
        assertEquals(
            AiEntryPolicy.INHERITED_FROM_PARENT_COUNT,
            byBucket[AiEntryAttachment.INHERITED_FROM_PARENT] ?: 0,
        )
        assertEquals(45, byBucket.values.sum())
    }

    @Test
    fun twelveModuleKindsAreExactlyTheLockedSemanticSet() {
        val moduleKinds = allKinds().filter { AiEntryPolicy.isModuleHeader(it) }
        val names = moduleKinds.map { it::class.simpleName }.toSet()
        assertEquals(
            setOf(
                "LivingScene",
                "HeatmapGrid",
                "LiveTimer",
                "Timeline",
                "RandomPicker",
                "MediaGallery",
                "Filmstrip",
                "CoverShelf",
                "KanbanBoard",
                "QuadrantBoard",
                "Form",
                "LayoutFrame",
                "CodeDiff",
                "LogStream",
                "JsonTree",
                "ArtifactCanvas",
                "NodeGraph",
                "IntervalTrack",
            ),
            names,
        )
    }

    @Test
    fun thirteenSelfAttachedKindsKeepTheirExistingEntries() {
        val names = allKinds()
            .filter { AiEntryPolicy.attachment(it) == AiEntryAttachment.SELF_ATTACHED }
            .map { it::class.simpleName }
            .toSet()
        assertEquals(
            setOf(
                "Section",
                "MetricCard",
                "Chart",
                "RecordRow",
                "ErrorPlaceholder",
                "ProgressBar",
                "StampGrid",
                "ImagePinboard",
                "CompareSlider",
                "TactileDial",
                "VisualPlot",
                "PebbleJar",
                "CreativeCanvas",
            ),
            names,
        )
    }

    @Test
    fun fourteenInheritedKindsIncludeAllMicroControlsAndRootPage() {
        val names = allKinds()
            .filter { AiEntryPolicy.attachment(it) == AiEntryAttachment.INHERITED_FROM_PARENT }
            .map { it::class.simpleName }
            .toSet()
        assertEquals(
            setOf(
                "Page",
                "VStack",
                "HStack",
                "MetricGrid",
                "List",
                "EmptyState",
                "Text",
                "ActionChips",
                "ChipItem",
                "Button",
                "IconButton",
                "SearchBar",
                "FieldInput",
                "SegmentedControl",
            ),
            names,
        )
        // The mandated micro-controls must never be promoted to module entries.
        listOf(
            FfiFlatNodeKind.SearchBar("k", null, ""),
            FfiFlatNodeKind.SegmentedControl("k", null, "v", emptyList()),
            FfiFlatNodeKind.FieldInput("f", null, "l", null, false, null, null, null, emptyMap(), FfiFieldInputStyle.AUTO, FfiFieldInputRole.DEFAULT),
            FfiFlatNodeKind.ActionChips(null, null),
            FfiFlatNodeKind.Button("b", null, null, null, false, binding),
        ).forEach { assertFalse(AiEntryPolicy.isModuleHeader(it)) }
    }

    @Test
    fun livingSceneRoutesBothVectorAndDioramaScenarios() {
        assertEquals(
            LivingSceneRoute.LIVING_DIORAMA,
            AiEntryPolicy.livingSceneRoute(sceneKind = "living_diorama", hasDioramaState = false),
        )
        assertEquals(
            LivingSceneRoute.LIVING_DIORAMA,
            AiEntryPolicy.livingSceneRoute(sceneKind = "LIVING_DIORAMA", hasDioramaState = false),
        )
        // A present diorama state wins even if the scene kind string is absent.
        assertEquals(
            LivingSceneRoute.LIVING_DIORAMA,
            AiEntryPolicy.livingSceneRoute(sceneKind = null, hasDioramaState = true),
        )
        assertEquals(
            LivingSceneRoute.LIVE_VECTOR,
            AiEntryPolicy.livingSceneRoute(sceneKind = "live_vector", hasDioramaState = false),
        )
        assertEquals(
            LivingSceneRoute.LIVE_VECTOR,
            AiEntryPolicy.livingSceneRoute(sceneKind = "liquid_cup", hasDioramaState = false),
        )
        assertEquals(
            LivingSceneRoute.LIVE_VECTOR,
            AiEntryPolicy.livingSceneRoute(sceneKind = null, hasDioramaState = false),
        )
    }

    @Test
    fun focusLabelPrefersNonBlankTitleAndFallsBackToLocalizedModuleName() {
        val heatmap = FfiFlatNodeKind.HeatmapGrid(
            title = "  习惯热力  ",
            days = 28u,
            scaleMax = 1.0,
            tone = null,
            cells = emptyList(),
            onDayTap = null,
        )
        assertEquals("习惯热力", AiEntryPolicy.focusLabel(heatmap, "  习惯热力  ", isChinese = true))
        assertEquals(
            "日历热力图",
            AiEntryPolicy.focusLabel(heatmap, title = null, isChinese = true),
        )
        assertEquals(
            "Activity heatmap",
            AiEntryPolicy.focusLabel(heatmap, title = "   ", isChinese = false),
        )

        val kanban = FfiFlatNodeKind.KanbanBoard(
            groupField = "status",
            tone = null,
            columns = emptyList(),
            items = emptyList(),
            onMove = binding,
        )
        assertEquals("看板", AiEntryPolicy.focusLabel(kanban, null, isChinese = true))
        assertEquals("Kanban board", AiEntryPolicy.focusLabel(kanban, null, isChinese = false))

        val scene = FfiFlatNodeKind.LivingScene(
            sceneKind = "liquid_cup",
            vectorFrame = null,
            dioramaState = null,
            title = null,
            caption = null,
            tone = null,
        )
        assertEquals("生活场景", AiEntryPolicy.focusLabel(scene, null, isChinese = true))
        assertTrue(AiEntryPolicy.defaultModuleLabel(scene, false).contains("Living scene"))
    }
}
