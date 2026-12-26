package app.holm.ui

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Item 103: plain-JVM coverage for [TalkBarVisibilityPolicy].
 *
 * Mirrors the Apple `Item103TalkBarVisibilityPolicyTests` matrix: Shaper sheet
 * open/closed crossed with the agent running phase. Running must not change the
 * decision because the shared session continues inside the Shaper sheet.
 */
class TalkBarVisibilityPolicyTest {
    @Test
    fun bottomBarVisibleWhenShaperClosed() {
        listOf(false, true).forEach { isAgentRunning ->
            assertTrue(
                "expected visible with sheet closed, agentRunning=$isAgentRunning",
                TalkBarVisibilityPolicy.shouldShowBottomTalkBar(showShaperSheet = false),
            )
        }
    }

    @Test
    fun bottomBarHiddenWhenShaperOpenIncludingWhileRunning() {
        listOf(false, true).forEach { isAgentRunning ->
            assertFalse(
                "expected hidden with sheet open, agentRunning=$isAgentRunning",
                TalkBarVisibilityPolicy.shouldShowBottomTalkBar(showShaperSheet = true),
            )
        }
    }

    @Test
    fun bottomBarRestoresAfterSheetCloses() {
        assertFalse(TalkBarVisibilityPolicy.shouldShowBottomTalkBar(showShaperSheet = true))
        assertTrue(TalkBarVisibilityPolicy.shouldShowBottomTalkBar(showShaperSheet = false))
    }
}
