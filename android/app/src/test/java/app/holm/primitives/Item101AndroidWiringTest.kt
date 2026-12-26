package app.holm.primitives

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * Item 101 Android parity wiring audit.
 *
 * The pure [AiEntryPolicyTest] proves the exhaustive 39-kind classification. This source
 * contract test proves the renderer actually wires the 12 module-header scenarios to
 * [ArenaCallbacks.onFocusNode] carrying the exact `node.irNodeId`, that the reusable header
 * helper/wrapper exists, and that no new gesture surface (`combinedClickable`) leaks into the
 * module primitive files (canvas / scroll / input areas stay untouched).
 *
 * These are JVM source scans (no Compose instrumentation), matching the V100 audit style.
 */
class Item101AndroidWiringTest {

    private fun resolveRepoRoot(): File {
        var dir: File? = File(System.getProperty("user.dir") ?: ".").canonicalFile
        repeat(6) {
            if (dir != null && File(dir, "android/app/src/main/java/app/holm").isDirectory) {
                return dir!!
            }
            dir = dir?.parentFile
        }
        error("Unable to locate repository root from user.dir=${System.getProperty("user.dir")}")
    }

    private val repoRoot: File = resolveRepoRoot()
    private val primitivesDir: File =
        File(repoRoot, "android/app/src/main/java/app/holm/primitives")

    private fun readPrimitive(name: String): String =
        File(primitivesDir, name).readText()

    private val rendererSource: String = readPrimitive("ArenaRenderer.kt")

    /** Extract the `is FfiFlatNodeKind.<Kind> -> { ... }` branch body from the renderer. */
    private fun branchBody(kind: String): String {
        val marker = "is FfiFlatNodeKind.$kind ->"
        val start = rendererSource.indexOf(marker)
        assertTrue("renderer must contain branch $kind", start >= 0)
        val next = rendererSource.indexOf("\n        is FfiFlatNodeKind.", start + marker.length)
        val end = if (next < 0) rendererSource.length else next
        return rendererSource.substring(start, end)
    }

    @Test
    fun allTwelveModuleBranchesForwardExactIrNodeIdToOnFocusNode() {
        val moduleKinds = listOf(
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
        )
        assertEquals(12, moduleKinds.size)
        moduleKinds.forEach { kind ->
            val body = branchBody(kind)
            assertTrue("$kind must forward node.irNodeId", body.contains("node.irNodeId"))
            // The AI focus callback snippet itself must carry irNodeId, never renderId.
            val focusIdx = body.indexOf("callbacks.onFocusNode")
            assertTrue("$kind must gate on callbacks.onFocusNode being present", focusIdx >= 0)
            val snippet = body.substring(focusIdx, (focusIdx + 500).coerceAtMost(body.length))
            assertTrue("$kind AI callback must use node.irNodeId", snippet.contains("node.irNodeId"))
            assertFalse("$kind AI callback must not use renderId", snippet.contains("renderId"))
            assertTrue(
                "$kind must wire the header entry (onFocusHeader or header row)",
                body.contains("onFocusHeader") || body.contains("HolmModuleAiHeaderRow"),
            )
        }
    }

    @Test
    fun livingSceneBranchRoutesBothScenariosThroughPolicy() {
        val body = branchBody("LivingScene")
        assertTrue(body.contains("AiEntryPolicy.livingSceneRoute("))
        assertTrue(body.contains("LivingSceneRoute.LIVING_DIORAMA"))
        assertTrue(body.contains("LivingSceneRoute.LIVE_VECTOR"))
        assertTrue(body.contains("HolmLivingDiorama("))
        assertTrue(body.contains("HolmLiveVector("))
        // Both render scenarios receive the same header callback.
        assertEquals(2, body.split("onFocusHeader = sceneFocus").size - 1)
    }

    @Test
    fun layoutFrameEntrySitsOutsideModeSwitching() {
        val body = branchBody("LayoutFrame")
        assertTrue(body.contains("HolmModuleAiHeaderRow("))
        val headerIdx = body.indexOf("HolmModuleAiHeaderRow(")
        val lensIdx = body.indexOf("HolmViewLens(")
        val frameIdx = body.indexOf("HolmLayoutFrame(")
        assertTrue(headerIdx in 0 until lensIdx)
        assertTrue(headerIdx < frameIdx)
        // The header is a sibling before the if/else, not inside tabs/carousel/lens content.
        assertTrue(body.contains("frameLabel"))
    }

    @Test
    fun formEntryIsTopHeaderOnlyAndNeverWrapsFields() {
        val body = branchBody("Form")
        val headerIdx = body.indexOf("HolmModuleAiHeaderRow(")
        assertTrue(headerIdx >= 0)
        // The header must precede the smart-fill bar and field rendering.
        val fillIdx = body.indexOf("SmartFormFillBar(")
        if (fillIdx >= 0) {
            assertTrue(headerIdx < fillIdx)
        }
    }

    @Test
    fun headerlessModulesOwnCompactHeaderRowsInAllLayoutBranches() {
        // Timeline: header before the empty-state early return.
        val timeline = readPrimitive("TimeRhythmPrimitives.kt")
        val timelineHeader = timeline.indexOf("HolmModuleAiHeaderRow(")
        val timelineEmpty = timeline.indexOf("No timeline entries yet")
        assertTrue(timelineHeader in 0 until timelineEmpty)

        // MediaGallery: header row appears twice (empty + populated layouts).
        val gallery = readPrimitive("GamifyMediaPrimitives.kt")
        assertEquals(2, gallery.split("HolmModuleAiHeaderRow(").size - 1)

        // CoverShelf and KanbanBoard each render the header in empty and populated branches.
        val showcase = readPrimitive("SpaceShowcasePrimitives.kt")
        assertTrue(showcase.contains("fun HolmCoverShelf("))
        assertTrue(showcase.contains("fun HolmKanbanBoard("))
        // Two header calls per module (empty + populated) = four total.
        assertEquals(4, showcase.split("HolmModuleAiHeaderRow(").size - 1)
    }

    @Test
    fun everyTargetComposableAcceptsOnFocusHeader() {
        val signatures = mapOf(
            "TimeRhythmPrimitives.kt" to listOf(
                "fun HolmHeatmapGrid(",
                "fun HolmLiveTimer(",
                "fun HolmTimeline(",
            ),
            "GamifyMediaPrimitives.kt" to listOf(
                "fun HolmRandomPicker(",
                "fun HolmMediaGallery(",
            ),
            "MediaV5Primitives.kt" to listOf("fun HolmFilmstrip("),
            "SpaceShowcasePrimitives.kt" to listOf(
                "fun HolmCoverShelf(",
                "fun HolmKanbanBoard(",
                "fun HolmQuadrantBoard(",
            ),
            "LiveVector.kt" to listOf("fun HolmLiveVector("),
            "LivingDiorama.kt" to listOf("fun HolmLivingDiorama("),
        )
        signatures.forEach { (fileName, fns) ->
            val src = readPrimitive(fileName)
            fns.forEach { fn ->
                val idx = src.indexOf(fn)
                assertTrue("$fileName must declare $fn", idx >= 0)
                // Signature spans to the closing `) {`; the new param must be inside it.
                val close = src.indexOf(") {", idx)
                val signature = src.substring(idx, close)
                assertTrue(
                    "$fn must accept onFocusHeader",
                    signature.contains("onFocusHeader: (() -> Unit)? = null"),
                )
            }
        }
    }

    @Test
    fun modulePrimitiveFilesNeverAddCombinedClickable() {
        // The only Item101 gesture surface is the shared HolmHeaderAiFocusWrapper in
        // ArenaRenderer. Module primitives must wrap header rows with it rather than inventing
        // combinedClickable on canvas/scroll/input/card surfaces.
        val touchedFiles = listOf(
            "TimeRhythmPrimitives.kt",
            "GamifyMediaPrimitives.kt",
            "MediaV5Primitives.kt",
            "SpaceShowcasePrimitives.kt",
            "LiveVector.kt",
            "LivingDiorama.kt",
        )
        touchedFiles.forEach { name ->
            val src = readPrimitive(name)
            assertFalse(
                "$name must not introduce combinedClickable; use HolmHeaderAiFocusWrapper",
                src.contains("combinedClickable"),
            )
        }
        assertTrue(rendererSource.contains("fun HolmHeaderAiFocusWrapper("))
        assertTrue(rendererSource.contains("fun HolmModuleAiHeaderRow("))
    }

    @Test
    fun microControlBranchesDoNotGainModuleHeaderEntries() {
        // Policy says these stay inherited-from-parent; the renderer branches must not sprout
        // an Item101 header row or focus callback.
        listOf(
            "FieldInput",
            "SearchBar",
            "SegmentedControl",
            "Button",
            "IconButton",
            "ChipItem",
            "ActionChips",
            "Text",
            "VStack",
            "HStack",
            "MetricGrid",
            "List",
            "EmptyState",
            "Page",
        ).forEach { kind ->
            val body = branchBody(kind)
            assertFalse(
                "$kind must not receive a new module header entry",
                body.contains("HolmModuleAiHeaderRow") || body.contains("onFocusHeader"),
            )
        }
    }

    @Test
    fun noHostAbsolutePathsInItem101AndroidSources() {
        listOf(
            "AiEntryPolicy.kt",
            "ArenaRenderer.kt",
            "TimeRhythmPrimitives.kt",
            "GamifyMediaPrimitives.kt",
            "MediaV5Primitives.kt",
            "SpaceShowcasePrimitives.kt",
            "LiveVector.kt",
            "LivingDiorama.kt",
        ).forEach { name ->
            assertFalse(
                "$name must not contain a literal /Users/ host path",
                readPrimitive(name).contains("/Users/"),
            )
        }
    }
}
