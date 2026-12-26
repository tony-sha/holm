package app.holm

import app.holm.core.SeedLocalizationOverlay
import app.holm.primitives.MAX_PEBBLES
import app.holm.primitives.PebbleItemModel
import app.holm.primitives.PebblePhysics
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.holm_ffi.FfiActionBinding
import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiFlatResolvedNode
import uniffi.holm_ffi.FfiFormMode
import uniffi.holm_ffi.FfiFormPresentation
import uniffi.holm_ffi.FfiHolmValue
import uniffi.holm_ffi.FfiIslandSummary
import uniffi.holm_ffi.FfiKanbanColumnMeta
import uniffi.holm_ffi.FfiKanbanItem
import uniffi.holm_ffi.FfiRefreshPolicy
import uniffi.holm_ffi.FfiResolvedArena
import uniffi.holm_ffi.FfiSegmentedOption
import java.io.File
import kotlin.math.abs

/**
 * Holm v1.0.0 WS-4 verification suite (`TC-V100-28`, `TC-V100-30`).
 *
 * Combines:
 * 1. Deterministic `PebblePhysics.step(...): Boolean` 60-pebble sleep convergence assertions.
 * 2. Non-destructive `SeedLocalizationOverlay` coverage for all 6 flagship + 3 classic seeds.
 * 3. JVM static source contract audit for TalkBack semantics, 48dp touch targets,
 *    `rememberHolmReducedMotion()`, and zero forbidden APIs / host paths.
 *
 * Note: JVM unit tests cannot execute a live TalkBack screen reader service; pair this suite
 * with a manual TalkBack walkthrough on a physical device or emulator before shipping.
 */
class V100AccessibilityTest {

    private fun resolveRepoRoot(): File {
        var dir: File? = File(System.getProperty("user.dir") ?: ".").canonicalFile
        repeat(6) {
            if (dir != null && File(dir, "app/src/main/java/app/holm").isDirectory) {
                return dir!!.parentFile
            }
            if (dir != null && File(dir, "android/app/src/main/java/app/holm").isDirectory) {
                return dir!!
            }
            dir = dir?.parentFile
        }
        error("Unable to locate repository root from user.dir=${System.getProperty("user.dir")}")
    }

    // -----------------------------------------------------------------------
    // 1. PebblePhysics.step(...): Boolean sleep convergence (TC-V100-28)
    // -----------------------------------------------------------------------

    @Test
    fun pebblePhysics60PebblesConvergeToSleepAndStayResting() {
        val items = (0 until MAX_PEBBLES).map { i ->
            PebbleItemModel(recordId = "pebble_$i", label = "Day ${i + 1}", value = 1.0, tone = "accent")
        }
        val widthPx = 360f
        val heightPx = 220f
        val insetPx = 14f
        val gravityPx = 1280f
        val sleepThresholdPx = 12f // ~4dp on 3x display
        val dt = 1f / 120f

        val bodies = PebblePhysics.initialBodies(
            items = items,
            widthPx = widthPx,
            heightPx = heightPx,
            insetPx = insetPx,
            minRadiusPx = 10f,
            maxRadiusPx = 14f,
            preSettle = false,
        )
        assertEquals(60, bodies.size)

        // Apply a shake impulse simulating user tapping Shake.
        bodies.forEachIndexed { idx, b ->
            val dir = if (idx % 2 == 0) 1f else -1f
            b.vx += dir * 160f
            b.vy -= 260f
        }

        // First step after impulse must NOT immediately claim rest.
        val firstResting = PebblePhysics.step(
            bodies = bodies,
            widthPx = widthPx,
            heightPx = heightPx,
            insetPx = insetPx,
            gravityPx = gravityPx,
            dt = dt,
            sleepThresholdPx = sleepThresholdPx,
        )
        assertFalse("Pebbles should be moving right after a shake impulse", firstResting)

        // Simulate real frame loop without artificial external drag: accumulate 0.4s of continuous rest.
        var restAccumSec = 0f
        var converged = false
        for (tick in 0 until 120 * 15) {
            val allResting = PebblePhysics.step(
                bodies = bodies,
                widthPx = widthPx,
                heightPx = heightPx,
                insetPx = insetPx,
                gravityPx = gravityPx,
                dt = dt,
                sleepThresholdPx = sleepThresholdPx,
            )
            restAccumSec = if (allResting) restAccumSec + dt else 0f
            if (restAccumSec >= 0.4f) {
                converged = true
                break
            }
        }
        assertTrue("Expected 60 pebbles to reach Boolean sleep=true for 0.4s", converged)

        // Snapshot resting coordinates and confirm subsequent step returns resting with zero drift.
        val snapshot = bodies.map { Triple(it.x, it.y, it.vx to it.vy) }
        val stillResting = PebblePhysics.step(
            bodies = bodies,
            widthPx = widthPx,
            heightPx = heightPx,
            insetPx = insetPx,
            gravityPx = gravityPx,
            dt = dt,
            sleepThresholdPx = sleepThresholdPx,
        )
        assertTrue("Once resting, subsequent step must remain resting", stillResting)
        bodies.forEachIndexed { idx, b ->
            val prev = snapshot[idx]
            assertEquals("Resting pebble x should not drift significantly", prev.first, b.x, 1.0f)
            assertEquals("Resting pebble y should not drift significantly", prev.second, b.y, 1.0f)
            assertTrue("x must be finite", b.x.isFinite())
            assertTrue("y must be finite", b.y.isFinite())
            assertTrue("vx must be finite", b.vx.isFinite())
            assertTrue("vy must be finite", b.vy.isFinite())
            assertTrue("x within bounds", b.x >= insetPx + b.radius - 0.5f && b.x <= widthPx - insetPx - b.radius + 0.5f)
            assertTrue("y within bounds", b.y >= insetPx + b.radius - 0.5f && b.y <= heightPx - insetPx - b.radius + 0.5f)
            assertTrue("speed below sleep threshold", abs(b.vx) + abs(b.vy) < sleepThresholdPx)
        }
    }

    @Test
    fun pebblePhysicsPreSettleForReducedMotionStartsFiniteAndContained() {
        val items = (0 until MAX_PEBBLES).map { i ->
            PebbleItemModel(recordId = "rm_$i", label = "Item $i", value = 1.0)
        }
        val bodies = PebblePhysics.initialBodies(
            items = items,
            widthPx = 340f,
            heightPx = 220f,
            insetPx = 14f,
            minRadiusPx = 10f,
            maxRadiusPx = 14f,
            preSettle = true,
        )
        assertEquals(MAX_PEBBLES, bodies.size)
        assertTrue(bodies.all { it.x.isFinite() && it.y.isFinite() && it.vx.isFinite() && it.vy.isFinite() })
    }

    // -----------------------------------------------------------------------
    // 2. SeedLocalizationOverlay coverage for 6 flagship + 3 classic seeds
    // -----------------------------------------------------------------------

    @Test
    fun seedLocalizationOverlayCoversAllNineStarterSeeds() {
        assertEquals(3, SeedLocalizationOverlay.classicSeedIslandIds.size)
        assertEquals(9, SeedLocalizationOverlay.starterSeedIslandIds.size)
        assertEquals(9, SeedLocalizationOverlay.builtInSeedIslandIds.size)

        val expectedStarter = setOf(
            "decision_journal",
            "life_lab",
            "temp_rule_lab",
            "weekend_handoff",
            "object_afterlife",
            "user_manual",
            "caffeine_tracker",
            "daily_ledger",
            "habit_pulse",
        )
        assertEquals(expectedStarter, SeedLocalizationOverlay.starterSeedIslandIds)

        // Flagship titles & enums EN/ZH (100% aligned with Apple SeedLocalizationOverlay.swift)
        assertEquals("Life Lab · 14-Day Experiment", SeedLocalizationOverlay.mapText("生活试验台", "life_lab", isEnglish = true))
        assertEquals("Energized", SeedLocalizationOverlay.localizedEnumDisplayValue("energized", "life_lab", isEnglish = true))
        assertEquals("精力充沛", SeedLocalizationOverlay.localizedEnumDisplayValue("energized", "life_lab", isEnglish = false))

        assertEquals("Weekend Handoff", SeedLocalizationOverlay.mapText("交接岛", "weekend_handoff", isEnglish = true))
        assertEquals("Handed Off", SeedLocalizationOverlay.localizedEnumDisplayValue("done", "weekend_handoff", isEnglish = true))
        assertEquals("已交接", SeedLocalizationOverlay.localizedEnumDisplayValue("done", "weekend_handoff", isEnglish = false))
        assertEquals("务必完成", SeedLocalizationOverlay.localizedEnumDisplayValue("must", "weekend_handoff", isEnglish = false))
        assertEquals("常规照护", SeedLocalizationOverlay.localizedEnumDisplayValue("normal", "weekend_handoff", isEnglish = false))
        assertEquals("Avoid", SeedLocalizationOverlay.localizedEnumDisplayValue("taboo", "weekend_handoff", isEnglish = true))

        assertEquals("Decision Journal", SeedLocalizationOverlay.mapText("选择日志", "decision_journal", isEnglish = true))
        assertEquals("Context organized; the call is yours", SeedLocalizationOverlay.mapText("整理材料，判断归你", "decision_journal", isEnglish = true))
        assertEquals("Reviewed", SeedLocalizationOverlay.localizedEnumDisplayValue("reviewed", "decision_journal", isEnglish = true))
        assertEquals("待回看 · 把握 56%", SeedLocalizationOverlay.mapText("pending · 把握 56%", "decision_journal", isEnglish = false))
        assertEquals("已复盘 · 把握 74%", SeedLocalizationOverlay.mapText("reviewed · 把握 74%", "decision_journal", isEnglish = false))
        assertEquals("Pending Review · 把握 56%", SeedLocalizationOverlay.mapText("pending · 把握 56%", "decision_journal", isEnglish = true))
        assertEquals("今日必处理 · 务必完成", SeedLocalizationOverlay.mapText("today · must", "weekend_handoff", isEnglish = false))

        assertEquals("rhythm", SeedLocalizationOverlay.mapSearchQueryForSeed("user_manual", "daily rhythm"))
        assertEquals("focus", SeedLocalizationOverlay.mapSearchQueryForSeed("user_manual", "deep focus"))
        assertEquals("inbox", SeedLocalizationOverlay.mapSearchQueryForSeed("user_manual", "pending review"))
        assertEquals("Adjust", SeedLocalizationOverlay.mapText("调整", "temp_rule_lab", isEnglish = true))
        assertEquals("Pending Review", SeedLocalizationOverlay.mapText("待确认", "user_manual", isEnglish = true))

        assertEquals("Object Afterlife", SeedLocalizationOverlay.mapText("物品余生", "object_afterlife", isEnglish = true))
        assertEquals("Patina", SeedLocalizationOverlay.localizedEnumDisplayValue("patina", "object_afterlife", isEnglish = true))
        assertEquals("岁月痕迹", SeedLocalizationOverlay.localizedEnumDisplayValue("patina", "object_afterlife", isEnglish = false))
        assertEquals("完好如新", SeedLocalizationOverlay.localizedEnumDisplayValue("mint", "object_afterlife", isEnglish = false))
        assertEquals("待修整", SeedLocalizationOverlay.localizedEnumDisplayValue("mending", "object_afterlife", isEnglish = false))
        assertEquals("上油养护", SeedLocalizationOverlay.localizedEnumDisplayValue("oil", "object_afterlife", isEnglish = false))
        assertEquals("Tune", SeedLocalizationOverlay.localizedEnumDisplayValue("tune", "object_afterlife", isEnglish = true))

        assertEquals("Temporary Rule Lab", SeedLocalizationOverlay.mapText("小型规则试行", "temp_rule_lab", isEnglish = true))
        assertEquals("Adjust", SeedLocalizationOverlay.localizedEnumDisplayValue("tweak", "temp_rule_lab", isEnglish = true))
        assertEquals("调整", SeedLocalizationOverlay.localizedEnumDisplayValue("tweak", "temp_rule_lab", isEnglish = false))
        assertEquals("第 1 天 · 保留", SeedLocalizationOverlay.mapText("第 1 天 · keep", "temp_rule_lab", isEnglish = false))
        assertEquals("Day 1 · Keep", SeedLocalizationOverlay.mapText("第 1 天 · keep", "temp_rule_lab", isEnglish = true))
        assertEquals("Day 14", SeedLocalizationOverlay.mapText("第 14 天", "life_lab", isEnglish = true))
        assertEquals("第 14 天", SeedLocalizationOverlay.mapText("Day 14", "life_lab", isEnglish = false))

        assertEquals("User Manual of Me", SeedLocalizationOverlay.mapText("个人说明书", "user_manual", isEnglish = true))
        assertEquals("Confirmed", SeedLocalizationOverlay.localizedEnumDisplayValue("confirmed", "user_manual", isEnglish = true))
        assertEquals("已确认", SeedLocalizationOverlay.localizedEnumDisplayValue("confirmed", "user_manual", isEnglish = false))

        // Classic 3 seeds remain intact
        assertEquals("Caffeine Radar", SeedLocalizationOverlay.mapText("咖啡因雷达", "caffeine_tracker", isEnglish = true))
        assertEquals("Dining", SeedLocalizationOverlay.localizedEnumDisplayValue("餐饮", "daily_ledger", isEnglish = true))
        assertEquals("Strength Training", SeedLocalizationOverlay.localizedEnumDisplayValue("力量训练", "habit_pulse", isEnglish = true))

        // N4: daily_ledger canonical kind tokens localize EN/ZH while storage stays canonical.
        assertEquals("Expense", SeedLocalizationOverlay.localizedEnumDisplayValue("expense", "daily_ledger", isEnglish = true))
        assertEquals("Income", SeedLocalizationOverlay.localizedEnumDisplayValue("income", "daily_ledger", isEnglish = true))
        assertEquals("支出", SeedLocalizationOverlay.localizedEnumDisplayValue("expense", "daily_ledger", isEnglish = false))
        assertEquals("收入", SeedLocalizationOverlay.localizedEnumDisplayValue("income", "daily_ledger", isEnglish = false))
        assertEquals("transfer", SeedLocalizationOverlay.localizedEnumDisplayValue("transfer", "daily_ledger", isEnglish = false))
        // Item 129 / R4-F03: AI-created islands show the generic zh label in zh (display only);
        // English keeps the canonical token.
        assertEquals("支出", SeedLocalizationOverlay.localizedEnumDisplayValue("expense", "reading_notes", isEnglish = false))
        assertEquals("expense", SeedLocalizationOverlay.localizedEnumDisplayValue("expense", "reading_notes", isEnglish = true))
    }

    @Test
    fun seedLocalizationOverlayReverseSearchAndNonDestructiveSummary() {
        assertEquals("餐饮", SeedLocalizationOverlay.mapSearchQueryForSeed("daily_ledger", "Dining"))
        assertEquals("力量训练", SeedLocalizationOverlay.mapSearchQueryForSeed("habit_pulse", "Strength"))
        assertEquals("done", SeedLocalizationOverlay.mapSearchQueryForSeed("weekend_handoff", "Handed Off"))
        assertEquals("patina", SeedLocalizationOverlay.mapSearchQueryForSeed("object_afterlife", "Patina"))
        assertEquals("keep", SeedLocalizationOverlay.mapSearchQueryForSeed("temp_rule_lab", "Keep"))
        assertEquals("confirmed", SeedLocalizationOverlay.mapSearchQueryForSeed("user_manual", "Confirmed"))
        assertEquals("reviewed", SeedLocalizationOverlay.mapSearchQueryForSeed("decision_journal", "Reviewed"))
        assertEquals("energized", SeedLocalizationOverlay.mapSearchQueryForSeed("life_lab", "Energized"))

        // Non-seed island and custom text pass through untouched
        assertEquals("Dining", SeedLocalizationOverlay.mapSearchQueryForSeed("custom_island", "Dining"))
        assertEquals("我的自定义标题", SeedLocalizationOverlay.mapText("我的自定义标题", "life_lab", isEnglish = true))

        val summary = FfiIslandSummary(
            islandId = "weekend_handoff",
            name = "交接岛",
            description = "三列交接看板配偏好与禁忌卡片，可一键导出离线单文件 HTML 发给家人或照护人。",
            icon = "tray",
            accent = "indigo",
            headRevId = "rev_1",
            schemaRev = 1L,
            recordCount = 7uL,
            createdAt = 1000L,
            updatedAt = 2000L,
        )
        val localized = SeedLocalizationOverlay.localizedSummary(summary, isEnglish = true)
        assertEquals("weekend_handoff", localized.islandId)
        assertEquals("Weekend Handoff", localized.name)
        assertTrue(localized.description!!.contains("offline HTML card"))
        // Original canonical name stays unchanged in ZH mode
        assertEquals("交接岛", SeedLocalizationOverlay.localizedSummary(summary, isEnglish = false).name)
    }

    @Test
    fun seedLocalizationOverlayPreservesCanonicalArenaKeys() {
        val arena = FfiResolvedArena(
            snapshotSeq = 1uL,
            refreshPolicy = FfiRefreshPolicy.ON_MUTATION_ONLY,
            rootIndex = 0u,
            nodes = listOf(
                FfiFlatResolvedNode(
                    irNodeId = "seg_1",
                    renderId = "r_seg_1",
                    desktopColumn = null,
                    kind = FfiFlatNodeKind.SegmentedControl(
                        stateKey = "bucket_filter",
                        label = "今日必处理",
                        currentValue = "today",
                        options = listOf(
                            FfiSegmentedOption(value = "today", label = "today", icon = null),
                            FfiSegmentedOption(value = "done", label = "done", icon = null),
                        ),
                    ),
                    childrenIndices = emptyList(),
                    diffStatus = null,
                    nodeStyle = null,
                ),
                FfiFlatResolvedNode(
                    irNodeId = "kb_1",
                    renderId = "r_kb_1",
                    desktopColumn = null,
                    kind = FfiFlatNodeKind.KanbanBoard(
                        groupField = "bucket",
                        tone = null,
                        columns = listOf(
                            FfiKanbanColumnMeta(key = "today", label = "today", count = 1u),
                            FfiKanbanColumnMeta(key = "done", label = "done", count = 0u),
                        ),
                        items = listOf(
                            FfiKanbanItem(
                                columnKey = "today",
                                recordId = "rec_42",
                                title = "喂猫",
                                subtitle = null,
                                trailing = "must",
                                onTap = null,
                            ),
                        ),
                        onMove = FfiActionBinding(action = "move_task", params = emptyMap(), confirm = null),
                    ),
                    childrenIndices = emptyList(),
                    diffStatus = null,
                    nodeStyle = null,
                ),
                FfiFlatResolvedNode(
                    irNodeId = "form_1",
                    renderId = "r_form_1",
                    desktopColumn = null,
                    kind = FfiFlatNodeKind.Form(
                        entity = "handoff_task",
                        mode = FfiFormMode.CREATE,
                        recordId = null,
                        submitAction = "add_task",
                        submitLabel = "保存",
                        initialValues = mapOf("bucket" to FfiHolmValue.Text("today")),
                        fieldDefaults = emptyMap(),
                        presentation = FfiFormPresentation.COMPACT,
                        collapsible = false,
                        triggerLabel = null,
                        aiAssistLabel = null,
                        samplePrompts = emptyList(),
                        systemFields = emptyList(),
                    ),
                    childrenIndices = emptyList(),
                    diffStatus = null,
                    nodeStyle = null,
                ),
            ),
            theme = null,
        )

        val localized = SeedLocalizationOverlay.localizedArena(arena, "weekend_handoff", isEnglish = true)
        val seg = localized.nodes[0].kind as FfiFlatNodeKind.SegmentedControl
        assertEquals("bucket_filter", seg.stateKey)
        assertEquals("today", seg.currentValue)
        assertEquals("today", seg.options[0].value)
        assertEquals("Do Today", seg.options[0].label)
        assertEquals("done", seg.options[1].value)
        assertEquals("Handed Off", seg.options[1].label)

        val kb = localized.nodes[1].kind as FfiFlatNodeKind.KanbanBoard
        assertEquals("today", kb.columns[0].key)
        assertEquals("Do Today", kb.columns[0].label)
        assertEquals("rec_42", kb.items[0].recordId)
        assertEquals("Must Do", kb.items[0].trailing)

        val form = localized.nodes[2].kind as FfiFlatNodeKind.Form
        assertEquals("add_task", form.submitAction)
        assertEquals("Save", form.submitLabel)
        assertEquals(FfiHolmValue.Text("today"), form.initialValues["bucket"])
    }

    // -----------------------------------------------------------------------
    // 3. Static TalkBack, 48dp touch target, ReducedMotion & forbidden APIs
    // -----------------------------------------------------------------------

    @Test
    fun ws4UiFilesDeclareTalkBackSemantics48dpAndReducedMotion() {
        val repoRoot = resolveRepoRoot()
        val kotlinRoot = File(repoRoot, "android/app/src/main/java/app/holm")

        val semanticsRequired = listOf(
            "primitives/VisualPlot.kt",
            "primitives/PebbleJar.kt",
            "primitives/LiveVector.kt",
            "primitives/LivingDiorama.kt",
            "primitives/Moodboard.kt",
            "primitives/NativeSketch.kt",
            "primitives/ViewLens.kt",
            "primitives/ArchetypeLayout.kt",
            "primitives/SpaceShowcasePrimitives.kt",
            "primitives/GamifyMediaPrimitives.kt",
            "primitives/MediaV5Primitives.kt",
            "primitives/TactileDial.kt",
            "agent/RoutineInbox.kt",
            "modelhub/ModelSettingsSheet.kt",
            "today/TodaySpaceScreen.kt",
            "ui/HolmRootApp.kt",
        )
        semanticsRequired.forEach { rel ->
            val file = File(kotlinRoot, rel)
            assertTrue("Missing file: $rel", file.isFile)
            val src = file.readText()
            assertTrue("$rel must declare semantics {", src.contains("semantics {"))
            assertTrue(
                "$rel must set contentDescription or stateDescription",
                src.contains("contentDescription =") || src.contains("stateDescription ="),
            )
        }

        val touchTarget48Required = listOf(
            "primitives/PebbleJar.kt",
            "primitives/Moodboard.kt",
            "primitives/NativeSketch.kt",
            "primitives/ViewLens.kt",
            "primitives/ArchetypeLayout.kt",
            "primitives/SpaceShowcasePrimitives.kt",
            "primitives/GamifyMediaPrimitives.kt",
            "primitives/MediaV5Primitives.kt",
            "primitives/TactileDial.kt",
            "agent/RoutineInbox.kt",
            "modelhub/ModelSettingsSheet.kt",
            "today/TodaySpaceScreen.kt",
            "ui/HolmRootApp.kt",
        )
        touchTarget48Required.forEach { rel ->
            val src = File(kotlinRoot, rel).readText()
            assertTrue("$rel must enforce >= 48.dp interactive targets", src.contains("48.dp"))
        }

        val reducedMotionRequired = listOf(
            "primitives/PebbleJar.kt",
            "primitives/LiveVector.kt",
            "primitives/LivingDiorama.kt",
            "primitives/ArchetypeLayout.kt",
            "primitives/GamifyMediaPrimitives.kt",
            "today/TodaySpaceScreen.kt",
        )
        reducedMotionRequired.forEach { rel ->
            val src = File(kotlinRoot, rel).readText()
            assertTrue("$rel must gate animations with rememberHolmReducedMotion()", src.contains("rememberHolmReducedMotion()"))
        }
    }

    @Test
    fun androidSourcesContainZeroForbiddenApisOrHostPaths() {
        val repoRoot = resolveRepoRoot()
        val kotlinRoot = File(repoRoot, "android/app/src/main/java/app/holm")
        val ktFiles = kotlinRoot.walkTopDown().filter { it.isFile && it.extension == "kt" }.toList()
        assertTrue("Expected Kotlin source files under $kotlinRoot", ktFiles.isNotEmpty())

        val violations = mutableListOf<String>()
        // Assembled from parts so this guard file itself does not carry a
        // contiguous host-home literal that the repository path scan flags.
        val hostPathPrefix = "/User" + "s/"
        ktFiles.forEach { file ->
            val text = file.readText()
            if (text.contains("clipToBounds")) {
                violations.add("${file.relativeTo(repoRoot)}: forbidden clipToBounds")
            }
            if (text.contains("LocalHolmReducedMotion")) {
                violations.add("${file.relativeTo(repoRoot)}: forbidden LocalHolmReducedMotion")
            }
            if (text.contains(hostPathPrefix)) {
                violations.add("${file.relativeTo(repoRoot)}: hardcoded host path " + hostPathPrefix)
            }
        }
        assertTrue("Forbidden API/path violations:\n${violations.joinToString("\n")}", violations.isEmpty())
    }
}
