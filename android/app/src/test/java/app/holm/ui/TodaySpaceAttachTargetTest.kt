package app.holm.ui

import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * Item 79 pure routing table: entering Today Space detaches the Agent from the
 * current island (activeIslandId -> null); leaving restores the island that was
 * active before entering. The ViewModel seam delegates to this helper so the
 * routing rule is table-tested without an Android/Compose harness.
 */
class TodaySpaceAttachTargetTest {

    data class Case(
        val showTodaySpace: Boolean,
        val currentIslandId: String?,
        val expected: String?,
    )

    @Test
    fun attachTargetFollowsTodaySpaceVisibility() {
        val cases = listOf(
            Case(showTodaySpace = true, currentIslandId = "coffee", expected = null),
            Case(showTodaySpace = false, currentIslandId = "coffee", expected = "coffee"),
            Case(showTodaySpace = true, currentIslandId = null, expected = null),
            Case(showTodaySpace = false, currentIslandId = null, expected = null),
            Case(showTodaySpace = false, currentIslandId = "tea", expected = "tea"),
            Case(showTodaySpace = true, currentIslandId = "tea", expected = null),
        )
        cases.forEach { c ->
            assertEquals(
                "show=$c.showTodaySpace current=${c.currentIslandId}",
                c.expected,
                todaySpaceAttachTarget(c.showTodaySpace, c.currentIslandId),
            )
        }
    }
}
