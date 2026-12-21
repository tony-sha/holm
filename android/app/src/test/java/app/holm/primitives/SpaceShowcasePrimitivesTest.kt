package app.holm.primitives

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SpaceShowcasePrimitivesTest {
    @Test
    fun attachmentIdValidatorEnforcesStrictLowercaseHex64() {
        val valid = "a".repeat(64)
        assertTrue(SpaceShowcaseLogic.isValidAttachmentId(valid))
        assertFalse(SpaceShowcaseLogic.isValidAttachmentId("holm-media://$valid"))
        assertFalse(SpaceShowcaseLogic.isValidAttachmentId("A".repeat(64)))
        assertFalse(SpaceShowcaseLogic.isValidAttachmentId("short"))

        val item = CoverItemModel(
            recordId = "r1",
            title = "Album",
            coverAttachmentId = "holm-media://$valid",
            progress = Double.NaN,
        )
        assertNull(item.safeAttachmentId)
        assertNull(item.safeProgress)
    }

    @Test
    fun deterministicCoverRecipeIsStableAndHonorsMonochrome() {
        val r1 = SpaceShowcaseLogic.coverRecipe("Kind of Blue", "Kind of Blue:Miles Davis", isMonochrome = false)
        val r2 = SpaceShowcaseLogic.coverRecipe("Kind of Blue", "Kind of Blue:Miles Davis", isMonochrome = false)
        assertEquals(r1, r2)
        assertEquals("K", r1.monogram)

        val mono = SpaceShowcaseLogic.coverRecipe("黑胶唱片", "黑胶唱片:vinyl", isMonochrome = true)
        assertTrue(mono.isVinylStyle)
        assertEquals(0xFFFFFFFF, mono.primaryArgb)
        assertEquals(0xFF000000, mono.foregroundArgb)
    }

    @Test
    fun kanbanGroupingPreservesEmptyColumnsAndAppendsUnexpected() {
        val columns = listOf(
            KanbanColumnModel("todo", "想听", 0),
            KanbanColumnModel("playing", "在听", 0),
            KanbanColumnModel("done", "已收", 0),
        )
        val items = listOf(
            KanbanItemModel("playing", "1", "Album A"),
            KanbanItemModel("archive", "2", "Album B"),
        )
        val grouped = SpaceShowcaseLogic.groupKanbanItems(columns, items)
        assertEquals(listOf("todo", "playing", "done", "archive"), grouped.map { it.column.key })
        assertEquals(0, grouped[0].items.size)
        assertEquals(1, grouped[1].column.count)
        assertEquals(1, grouped[3].items.size)
    }

    @Test
    fun quadrantProjectionClampsNonFiniteAndInvertsYAxis() {
        val (cx, cy) = SpaceShowcaseLogic.projectPoint(Double.NaN, Double.POSITIVE_INFINITY, 240f, 240f, 20f)
        assertEquals(120f, cx, 0.01f)
        assertEquals(120f, cy, 0.01f)

        val (tx, ty) = SpaceShowcaseLogic.projectPoint(2.0, 1.5, 240f, 240f, 20f)
        assertEquals(220f, tx, 0.01f)
        assertEquals(20f, ty, 0.01f)
    }

    @Test
    fun shelfColumnsAndQuadrantLabelsFallbackSafely() {
        assertEquals(2, SpaceShowcaseLogic.clampShelfColumns(0))
        assertEquals(5, SpaceShowcaseLogic.clampShelfColumns(9))
        assertEquals(listOf("Q1 High+", "Q2 High-", "Q3 Low-", "Q4 Low+"), SpaceShowcaseLogic.resolvedQuadrantLabels(listOf("only"), isEnglish = true))
        assertEquals(listOf("高能·愉悦", "高能·紧绷", "低能·平静", "低能·低落"), SpaceShowcaseLogic.resolvedQuadrantLabels(emptyList(), isEnglish = false))
    }
}
