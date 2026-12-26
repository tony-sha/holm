package app.holm.primitives

import android.app.Application
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.holm_ffi.FfiActionBinding
import uniffi.holm_ffi.FfiConfirmSpec
import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiFlatResolvedNode
import uniffi.holm_ffi.FfiHolmValue
import uniffi.holm_ffi.FfiRefreshPolicy
import uniffi.holm_ffi.FfiResolvedArena

/**
 * Item 114 P1 rework (B-CARD-01): real Compose layout regression for the
 * projected travel-wish record row on phone widths.
 *
 * The first delivery placed record row + two text-bearing `IconButton`s in one
 * HStack. The HStack branch applies `Modifier.weight(1f)` to every child but the
 * `IconButton` branch ignores its modifier, so each button stays intrinsic
 * (~96dp). At 360dp the RecordRow text column collapsed to ~88dp while the
 * localized subtitle ("日本京都 · 想去程度 5/5 · 未打卡", ~169dp at labelSmall
 * 11sp) was single-line ellipsized, hiding the scale/status tail.
 *
 * These tests render the actual [ArenaRenderer] with the exact projected node
 * shape (List card -> VStack cluster -> RecordRow + action HStack of two
 * IconButtons) under Robolectric, inside the real page geometry: 16dp horizontal
 * page padding (HolmRootApp) and the theme default cardPadding (14dp,
 * COMFORTABLE spec). They assert the REAL measured width constraints and
 * semantics bounds, plus real clicks/bindings.
 *
 * Honest metric limitations:
 *  - Robolectric's android-all jar ships no font files and its Paint/
 *    TextMeasurer shadow returns a stub ~1px advance per glyph (both CJK and
 *    Latin; verified via Paint.measureText), so glyph-level overflow / ellipsis
 *    cannot be measured in this JVM. Completeness of the locked subtitle strings
 *    is therefore covered by [Item114SubtitleWidthPolicyTest], which measures
 *    the exact FFI-locked strings with a deliberately conservative advance
 *    model against the real column widths asserted here (300/333/352dp).
 *  - Robolectric's default activity window is only 320dp wide and coerces a
 *    plain `Modifier.width(360.dp)` to the incoming max constraint. The host
 *    box therefore uses [Modifier.requiredWidth] to inject each target phone
 *    width and obtain a genuine Compose layout pass with real constraints; the
 *    real 16dp page and 14dp card paddings then yield the exact 300/333/352dp
 *    text-column widths of a 360/393/412dp device.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
class Item114RowLayoutRobolectricTest {

    @get:Rule
    val composeRule = createComposeRule()

    private val recordId = "01J9Z8K3M2VQ7WX4Y6ABCD"
    private val subtitle = "日本京都 · 想去程度 5/5 · 未打卡"

    // --- Exact projected fixture (see compat_item114.rs) ---------------------

    private fun editBinding() = FfiActionBinding(
        action = "it114_open_edit_destination",
        params = mapOf("record_id" to FfiHolmValue.Text(recordId)),
        confirm = null,
    )

    private fun checkInBinding() = FfiActionBinding(
        action = "check_in",
        params = mapOf("id" to FfiHolmValue.Text(recordId)),
        confirm = null,
    )

    private fun deleteBinding() = FfiActionBinding(
        action = "it114_delete_destination",
        params = mapOf("record_id" to FfiHolmValue.Text(recordId)),
        confirm = FfiConfirmSpec(
            title = "确认删除旅行愿望？",
            message = "删除后该记录将无法恢复。",
            confirmLabel = "删除",
            cancelLabel = "取消",
            destructive = true,
        ),
    )

    /**
     * Node indices: 0 List, 1 cluster VStack, 2 RecordRow, 3 actions HStack,
     * 4 check-in IconButton, 5 delete IconButton.
     */
    private fun buildArena(): FfiResolvedArena {
        fun node(
            id: String,
            kind: FfiFlatNodeKind,
            children: List<UInt> = emptyList(),
        ) = FfiFlatResolvedNode(
            irNodeId = id,
            renderId = id,
            desktopColumn = null,
            kind = kind,
            childrenIndices = children,
            diffStatus = null,
            nodeStyle = null,
        )

        val row = node(
            "it114_row_destination",
            FfiFlatNodeKind.RecordRow(
                title = "京都岚山",
                subtitle = subtitle,
                trailing = null,
                badge = null,
                tone = null,
                progress = null,
                onTap = editBinding(),
            ),
        )
        val checkIn = node(
            "it114_btn_destination_check_in_0",
            FfiFlatNodeKind.IconButton(
                icon = "checkmark.circle",
                label = "打卡",
                shortcut = null,
                disabled = false,
                action = checkInBinding(),
            ),
        )
        val delete = node(
            "it114_delete_btn_destination",
            FfiFlatNodeKind.IconButton(
                icon = "trash",
                label = "删除",
                shortcut = null,
                disabled = false,
                action = deleteBinding(),
            ),
        )
        val actionsRow = node(
            "it114_actions_destination",
            FfiFlatNodeKind.HStack(spacing = 8u, alignment = null),
            children = listOf(4u, 5u),
        )
        val cluster = node(
            "it114_cluster_destination",
            FfiFlatNodeKind.VStack(spacing = 8u, alignment = null),
            children = listOf(2u, 3u),
        )
        val list = node(
            "it114_list_destination",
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
            children = listOf(1u),
        )
        return FfiResolvedArena(
            snapshotSeq = 1UL,
            refreshPolicy = FfiRefreshPolicy.ON_MUTATION_ONLY,
            rootIndex = 0u,
            nodes = listOf(list, cluster, row, actionsRow, checkIn, delete),
            theme = null,
        )
    }

    private fun renderAt(widthDp: Int, actions: MutableList<FfiActionBinding>) {
        composeRule.setContent {
            MaterialTheme {
                // The Robolectric window is only 320dp wide. The outer
                // fillMaxWidth box absorbs the window; the tagged host is a
                // bare requiredWidth box so its semantics bounds equal the
                // injected phone width (a tag placed after padding reports the
                // padded content area rather than the full box).
                Box(modifier = Modifier.fillMaxWidth()) {
                    Box(
                        modifier = Modifier
                            .requiredWidth(widthDp.dp)
                            .testTag("item114_host"),
                    ) {
                        // HolmRootApp hosts ArenaRenderer with 16dp horizontal
                        // page padding.
                        Box(modifier = Modifier.padding(horizontal = 16.dp)) {
                            ArenaRenderer(
                                arena = buildArena(),
                                callbacks = ArenaCallbacks(
                                    onAction = { binding, _ -> actions.add(binding) },
                                    onStateChange = { _, _ -> },
                                ),
                            )
                        }
                    }
                }
            }
        }
        composeRule.waitForIdle()
    }

    private fun px(dp: Int): Float = with(composeRule.density) { dp.dp.toPx() }

    private fun assertLayoutAt(widthDp: Int) {
        val actions = mutableListOf<FfiActionBinding>()
        renderAt(widthDp, actions)

        // Horizontal positions are relative to the injected-width host so a
        // root placement offset cannot make the test window-dependent.
        val hostBounds = composeRule
            .onNodeWithTag("item114_host", useUnmergedTree = true)
            .fetchSemanticsNode()
            .boundsInRoot
        assertEquals("host must carry the injected width", px(widthDp), hostBounds.width, 1.5f)

        // --- Real text-column width: full card width, not the old ~88dp ----
        // Chain: screen width - 2*16 page padding - 2*14 cardPadding.
        val expectedColumnWidth = widthDp - 2 * 16 - 2 * 14
        val column = composeRule.onNodeWithTag("item114_record_title_column", useUnmergedTree = true)
        column.assertIsDisplayed()
        val columnBounds = column.fetchSemanticsNode().boundsInRoot
        assertEquals(
            "title column width at ${widthDp}dp must be ${expectedColumnWidth}dp",
            px(expectedColumnWidth),
            columnBounds.width,
            1.5f,
        )
        assertEquals(
            "title column must start 30dp from host (16 page + 14 card padding)",
            px(30),
            columnBounds.left - hostBounds.left,
            1.5f,
        )

        // The locked subtitle is present and laid out inside that column.
        val subtitleNode = composeRule.onNodeWithText(subtitle, useUnmergedTree = true)
        subtitleNode.assertIsDisplayed()
        val subtitleBounds = subtitleNode.fetchSemanticsNode().boundsInRoot
        assertTrue(
            "subtitle left edge must align with the title column: $subtitleBounds vs $columnBounds",
            subtitleBounds.left >= columnBounds.left - 1f,
        )
        assertTrue(
            "subtitle must stay inside the title column: $subtitleBounds vs $columnBounds",
            subtitleBounds.right <= columnBounds.right + 1f,
        )

        // --- Buttons: enabled, below the row, non-overlapping, inside card ----
        val actionsRow = composeRule.onNodeWithTag("item114_actions_row", useUnmergedTree = true)
        actionsRow.assertIsDisplayed()
        val actionsRowBounds = actionsRow.fetchSemanticsNode().boundsInRoot
        assertEquals(
            "action row must span the card width at ${widthDp}dp",
            px(widthDp - 32),
            actionsRowBounds.width,
            1.5f,
        )
        assertEquals(
            "action row must start 16dp from host (card left edge)",
            px(16),
            actionsRowBounds.left - hostBounds.left,
            1.5f,
        )

        val checkIn = composeRule.onNodeWithText("打卡")
        val delete = composeRule.onNodeWithText("删除")
        checkIn.assertIsEnabled()
        delete.assertIsEnabled()

        val checkInBounds = checkIn.fetchSemanticsNode().boundsInRoot
        val deleteBounds = delete.fetchSemanticsNode().boundsInRoot
        assertTrue("check-in button must have positive width", checkInBounds.width > 0f)
        assertTrue("delete button must have positive width", deleteBounds.width > 0f)
        assertEquals(
            "check-in must align with the record text column at 30dp on ${widthDp}dp",
            px(30),
            checkInBounds.left - hostBounds.left,
            1.5f,
        )
        assertEquals(
            "action row must reserve 10dp below the buttons at ${widthDp}dp: " +
                "rowBottom=${actionsRowBounds.bottom} buttonBottom=${checkInBounds.bottom}",
            px(10),
            actionsRowBounds.bottom - checkInBounds.bottom,
            1.5f,
        )
        assertTrue(
            "buttons must not overlap at ${widthDp}dp: checkIn=$checkInBounds delete=$deleteBounds",
            checkInBounds.right <= deleteBounds.left + 0.5f,
        )
        // Actions live in their own row under the RecordRow (VStack restructure).
        assertTrue(
            "action row must sit below the record row at ${widthDp}dp: " +
                "columnBottom=${columnBounds.bottom} checkInTop=${checkInBounds.top}",
            checkInBounds.top >= columnBounds.bottom + px(12) - 1.5f,
        )
        // Card content spans [16dp, width-16dp]; both buttons stay inside it.
        assertTrue(
            "check-in must stay inside card at ${widthDp}dp: $checkInBounds",
            checkInBounds.left >= hostBounds.left + px(16) - 1f &&
                checkInBounds.right <= hostBounds.right - px(16) + 1f,
        )
        assertTrue(
            "delete must stay inside card at ${widthDp}dp: $deleteBounds",
            deleteBounds.left >= hostBounds.left + px(16) - 1f &&
                deleteBounds.right <= hostBounds.right - px(16) + 1f,
        )

        // --- Buttons execute the exact projected bindings -------------------
        checkIn.performClick()
        delete.performClick()
        composeRule.waitForIdle()
        assertEquals(2, actions.size)
        assertEquals("check_in", actions[0].action)
        assertEquals(recordId, (actions[0].params["id"] as FfiHolmValue.Text).value)
        assertEquals("it114_delete_destination", actions[1].action)
        assertEquals(recordId, (actions[1].params["record_id"] as FfiHolmValue.Text).value)
        assertNotNull("delete must retain its confirm spec for the upstream gate", actions[1].confirm)
        assertTrue(actions[1].confirm!!.destructive)
    }

    @Test
    fun subtitleColumnFullWidthAndButtonsUsableAt360dp() = assertLayoutAt(360)

    @Test
    fun subtitleColumnFullWidthAndButtonsUsableAt393dp() = assertLayoutAt(393)

    @Test
    fun subtitleColumnFullWidthAndButtonsUsableAt412dp() = assertLayoutAt(412)

    @Test
    fun recordRowTapFiresEditBinding() {
        val actions = mutableListOf<FfiActionBinding>()
        renderAt(360, actions)
        // The merged clickable RecordRow Column carries the subtitle text.
        composeRule.onNodeWithText(subtitle).performClick()
        composeRule.waitForIdle()
        assertEquals(1, actions.size)
        assertEquals("it114_open_edit_destination", actions[0].action)
        assertEquals(recordId, (actions[0].params["record_id"] as FfiHolmValue.Text).value)
    }
}
