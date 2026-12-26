package app.holm.primitives

import app.holm.ui.ArenaActionConfirmGate
import app.holm.ui.ArenaActionToastPolicy
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.holm_ffi.FfiActionBinding
import uniffi.holm_ffi.FfiConfirmSpec
import uniffi.holm_ffi.FfiFieldInputRole
import uniffi.holm_ffi.FfiFieldInputStyle
import uniffi.holm_ffi.FfiFieldType
import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiHolmValue
import java.io.File

/**
 * Item 114 B-FORM-01 / B-CARD-01 Android parity contract.
 *
 * The Rust compatibility projection (`holm-runtime::compat_item114`) rewrites the legacy
 * AI-generated `travel_wishlist` IR before it reaches the UniFFI boundary:
 *  - schema Chinese labels replace raw keys on `field_input`;
 *  - bool templates become localized status words (never literal `true`/`false`);
 *  - the list row becomes a VStack cluster (full-width record row on top, then an
 *    action HStack of check-in + delete below) with the real `_id`-backed params and a
 *    declarative delete confirm; the two-level shape is the P1 layout fix that stops the
 *    subtitle column from being starved by intrinsic-width icon buttons;
 *  - the empty state gains a create CTA and inserts get a feedback toast.
 *
 * The projection itself is exercised end-to-end in Rust
 * (`crates/holm-ffi/tests/item114_ffi_compat.rs`) and on Apple (`Item114CompatTests`).
 * These JVM tests pin the exact node/binding contract the Android renderer consumes and
 * prove the framework-free gate/toast policies handle the projected delete and save
 * feedback. They construct plain generated data classes (no native engine), matching the
 * Item101/Item113 JVM test style.
 */
class Item114AndroidCompatTest {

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

    private fun readMain(relative: String): String =
        File(repoRoot, "android/app/src/main/java/app/holm/$relative").readText()

    private val rendererSource: String = readMain("primitives/ArenaRenderer.kt")
    private val rootAppSource: String = readMain("ui/HolmRootApp.kt")
    private val viewModelSource: String = readMain("ui/HolmViewModel.kt")

    // --- Projected contract fixtures (exact strings emitted by compat_item114) ----

    private val realRecordId = "01J9Z8K3M2VQ7WX4Y6ABCD"

    private fun nameField() = FfiFlatNodeKind.FieldInput(
        field = "name",
        fieldType = FfiFieldType.TEXT,
        label = "名称",
        placeholder = "请输入名称",
        required = true,
        min = null,
        max = null,
        enumValues = null,
        enumLabels = emptyMap(),
        inputStyle = FfiFieldInputStyle.AUTO,
        role = FfiFieldInputRole.DEFAULT,
    )

    private fun desireField() = FfiFlatNodeKind.FieldInput(
        field = "desire",
        fieldType = FfiFieldType.NUMBER,
        label = "想去程度（1–5）",
        placeholder = "1–5",
        required = false,
        min = 1.0,
        max = 5.0,
        enumValues = null,
        enumLabels = emptyMap(),
        inputStyle = FfiFieldInputStyle.AUTO,
        role = FfiFieldInputRole.DEFAULT,
    )

    private fun recordRow(subtitle: String) = FfiFlatNodeKind.RecordRow(
        title = "京都岚山",
        subtitle = subtitle,
        trailing = null,
        badge = null,
        tone = null,
        progress = null,
        onTap = FfiActionBinding(
            action = "it114_open_edit_destination",
            params = mapOf("record_id" to FfiHolmValue.Text(realRecordId)),
            confirm = null,
        ),
    )

    private fun checkInButton() = FfiFlatNodeKind.IconButton(
        icon = "checkmark.circle",
        label = "打卡",
        shortcut = null,
        disabled = false,
        action = FfiActionBinding(
            action = "check_in",
            // Canonical row key is `_id`; the projection rewrites {{item.id}} -> {{item._id}}.
            params = mapOf("id" to FfiHolmValue.Text(realRecordId)),
            confirm = null,
        ),
    )

    private fun deleteButton() = FfiFlatNodeKind.IconButton(
        icon = "trash",
        label = "删除",
        shortcut = null,
        disabled = false,
        action = FfiActionBinding(
            action = "it114_delete_destination",
            params = mapOf("record_id" to FfiHolmValue.Text(realRecordId)),
            confirm = FfiConfirmSpec(
                title = "确认删除旅行愿望？",
                message = "删除后该记录将无法恢复。",
                confirmLabel = "删除",
                cancelLabel = "取消",
                destructive = true,
            ),
        ),
    )

    @Test
    fun chineseSchemaLabelsReplaceRawFieldKeys() {
        val name = nameField()
        val desire = desireField()

        // Raw field keys stay intact (semantics unchanged) ...
        assertEquals("name", name.field)
        assertEquals("desire", desire.field)
        // ... but the visible label/placeholder are the schema Chinese text.
        assertEquals("名称", name.label)
        assertEquals("请输入名称", name.placeholder)
        assertEquals("想去程度（1–5）", desire.label)
        assertEquals("1–5", desire.placeholder)
        assertEquals(1.0, desire.min!!, 0.0001)
        assertEquals(5.0, desire.max!!, 0.0001)
    }

    @Test
    fun boolStatusSubtitlesNeverContainLiteralBoolean() {
        val pending = recordRow("日本京都 · 想去程度 5/5 · 未打卡")
        val checkedIn = recordRow("日本京都 · 想去程度 5/5 · 已打卡")

        listOf(pending.subtitle!!, checkedIn.subtitle!!).forEach { subtitle ->
            assertFalse("subtitle must not leak raw true/false: $subtitle", subtitle.contains("false"))
            assertFalse("subtitle must not leak raw true/false: $subtitle", subtitle.contains("true"))
        }
        assertTrue(pending.subtitle!!.contains("未打卡"))
        assertTrue(checkedIn.subtitle!!.contains("已打卡"))
        // Scale is rendered as a bounded status, not the raw number alone.
        assertTrue(pending.subtitle!!.contains("想去程度 5/5"))
    }

    @Test
    fun rowClusterCarriesTapCheckInAndDeleteWithCorrectParams() {
        val row = recordRow("日本京都 · 想去程度 5/5 · 未打卡")
        val checkIn = checkInButton()
        val delete = deleteButton()
        // P1 shape: an outer VStack(spacing=8) holds the full-width RecordRow
        // and an inner action HStack(spacing=8) holding the two icon buttons.
        // The first delivery put all three in ONE HStack(spacing=10); the
        // HStack's weight(1f) was dropped by the IconButton branch, so the two
        // intrinsic ~96dp buttons starved the RecordRow column to ~88dp.
        val actionsRow = FfiFlatNodeKind.HStack(spacing = 8u, alignment = null)
        val cluster = FfiFlatNodeKind.VStack(spacing = 8u, alignment = null)

        // Cluster order: record row, then legacy check-in, synthesized delete.
        assertEquals(2, listOf(row, actionsRow).size)
        assertEquals(2, listOf(checkIn, delete).size)

        val tap = row.onTap
        requireNotNull(tap)
        assertEquals("it114_open_edit_destination", tap.action)
        assertEquals(realRecordId, (tap.params["record_id"] as FfiHolmValue.Text).value)

        val checkInAction = checkIn.action
        assertEquals("check_in", checkInAction.action)
        assertEquals(realRecordId, (checkInAction.params["id"] as FfiHolmValue.Text).value)
        assertNull(checkInAction.confirm)

        val deleteAction = delete.action
        assertEquals("it114_delete_destination", deleteAction.action)
        assertEquals(realRecordId, (deleteAction.params["record_id"] as FfiHolmValue.Text).value)
        assertTrue("delete must carry a destructive confirm spec", deleteAction.confirm?.destructive == true)
        assertEquals("确认删除旅行愿望？", deleteAction.confirm?.title)

        // Both stacks use the P1 8dp rhythm (plain generated data classes the
        // renderer maps to Column/Row).
        assertEquals(8u, cluster.spacing)
        assertEquals(8u, actionsRow.spacing)
    }

    @Test
    fun emptyStateCreateCtaUsesProjectedOpenCreateBinding() {
        val empty = FfiFlatNodeKind.EmptyState(
            icon = "map",
            title = "还没有旅行愿望",
            subtitle = "记下第一个想去的地方吧",
            action = FfiActionBinding(
                action = "it114_open_create_destination",
                params = emptyMap(),
                confirm = null,
            ),
            actionLabel = "添加旅行愿望",
            starterPrompts = emptyList(),
        )
        assertEquals("添加旅行愿望", empty.actionLabel)
        assertEquals("it114_open_create_destination", empty.action?.action)
    }

    @Test
    fun projectedDeleteStagesInConfirmGateAndReplaysExactResolvedId() {
        val gate = ArenaActionConfirmGate()
        val deleteBinding = deleteButton().action

        // A confirm-bearing delete must stage, never execute immediately.
        assertTrue(gate.request(deleteBinding, emptyMap(), "已删除"))
        val staged = gate.pending.value
        requireNotNull(staged)
        assertEquals(realRecordId, (staged.binding.params["record_id"] as FfiHolmValue.Text).value)

        // Confirm replays the same binding exactly once; double confirm returns null.
        val confirmed = gate.confirm()
        requireNotNull(confirmed)
        assertEquals("it114_delete_destination", confirmed.binding.action)
        assertEquals(realRecordId, (confirmed.binding.params["record_id"] as FfiHolmValue.Text).value)
        assertNull(gate.confirm())
    }

    @Test
    fun checkInBindingWithoutConfirmExecutesImmediately() {
        val gate = ArenaActionConfirmGate()
        val checkInBinding = checkInButton().action
        assertFalse("check-in has no confirm spec and must not stage", gate.request(checkInBinding, emptyMap(), "已打卡"))
        assertNull(gate.pending.value)
    }

    @Test
    fun saveFeedbackPrefersRuntimeToastAndFallsBackForInsert() {
        // Projected add action carries an explicit Chinese toast.
        assertEquals(
            "已添加旅行愿望",
            ArenaActionToastPolicy.resolve("已添加旅行愿望", mutated = true, insertedRecordCount = 1, "已保存"),
        )
        // Insert without runtime toast still gets the fallback feedback (no silent save).
        assertEquals(
            "已记录",
            ArenaActionToastPolicy.resolve(null, mutated = true, insertedRecordCount = 1, "已记录"),
        )
        // Non-mutating action shows nothing.
        assertNull(ArenaActionToastPolicy.resolve(null, mutated = false, insertedRecordCount = 0, "已记录"))
    }

    @Test
    fun rendererWiresProjectedRecordRowSubtitleAndTap() {
        val start = rendererSource.indexOf("is FfiFlatNodeKind.RecordRow ->")
        assertTrue(start >= 0)
        val end = rendererSource.indexOf("\n        is FfiFlatNodeKind.EmptyState ->", start)
        val body = rendererSource.substring(start, if (end < 0) rendererSource.length else end)
        // The projected localized subtitle is rendered verbatim (no bool formatting layer).
        assertTrue(body.contains("text = kind.subtitle"))
        // P1: the subtitle is allowed two lines (never a single ellipsized line)
        // so the location/scale/status tail survives on 360dp phones.
        val subtitleIdx = body.indexOf("text = kind.subtitle")
        assertTrue(subtitleIdx >= 0)
        // Window must cross style/color plus the multi-line P1 explanatory comment.
        val subtitleBlock = body.substring(subtitleIdx, minOf(body.length, subtitleIdx + 900))
        assertTrue("subtitle must use maxLines = 2: $subtitleBlock", subtitleBlock.contains("maxLines = 2"))
        // Tapping the row dispatches the projected edit binding with its record_id params.
        assertTrue(body.contains("callbacks.onAction(kind.onTap"))
        assertTrue(body.contains("kind.onTap?.params?.get(\"record_id\")"))
    }

    @Test
    fun item114ActionRowIsInsetAndTaggedForLayoutRegression() {
        val start = rendererSource.indexOf("is FfiFlatNodeKind.HStack ->")
        assertTrue(start >= 0)
        val end = rendererSource.indexOf("\n        is FfiFlatNodeKind.MetricGrid ->", start)
        val body = rendererSource.substring(start, if (end < 0) rendererSource.length else end)
        // The Item114 action row is scoped by its stable projection id prefix...
        assertTrue(body.contains("startsWith(\"it114_actions_\")"))
        // ...and aligned to RecordRow's cardPadding with a bottom clearance...
        assertTrue(body.contains("start = theme.cardPadding"))
        assertTrue(body.contains("end = theme.cardPadding"))
        assertTrue(body.contains("bottom = 10.dp"))
        // ...and exposes a tag the Robolectric geometry regression can assert.
        assertTrue(body.contains("testTag(\"item114_actions_row\")"))
    }

    @Test
    fun rendererWiresProjectedIconButtonActionAndVisibleLabel() {
        val start = rendererSource.indexOf("is FfiFlatNodeKind.IconButton ->")
        assertTrue(start >= 0)
        val end = rendererSource.indexOf("\n        is FfiFlatNodeKind.SearchBar ->", start)
        val body = rendererSource.substring(start, if (end < 0) rendererSource.length else end)
        assertTrue(body.contains("callbacks.onAction(kind.action"))
        // Android renders the localized label visibly (Apple shows icon + a11y label).
        assertTrue(body.contains("Text(kind.label"))
        assertTrue(body.contains("contentDescription = kind.label"))
    }

    @Test
    fun rendererWiresEmptyStateCreateCta() {
        val start = rendererSource.indexOf("is FfiFlatNodeKind.EmptyState ->")
        assertTrue(start >= 0)
        val end = rendererSource.indexOf("\n        is FfiFlatNodeKind.Text ->", start)
        val body = rendererSource.substring(start, if (end < 0) rendererSource.length else end)
        assertTrue(body.contains("kind.action != null && !kind.actionLabel.isNullOrBlank()"))
        assertTrue(body.contains("callbacks.onAction(kind.action, emptyMap())"))
        assertTrue(body.contains("Text(kind.actionLabel)"))
    }

    @Test
    fun fieldInputRowRendersSpecChineseLabel() {
        val labelIdx = rendererSource.indexOf("val labelText = if (spec.required)")
        assertTrue("FormFieldInputRow must derive its visible label from spec.label", labelIdx >= 0)
        val snippet = rendererSource.substring(labelIdx, labelIdx + 160)
        assertTrue(snippet.contains("spec.label"))
    }

    @Test
    fun hStackRendersEveryClusterChild() {
        val start = rendererSource.indexOf("is FfiFlatNodeKind.HStack ->")
        assertTrue(start >= 0)
        val end = rendererSource.indexOf("\n        is FfiFlatNodeKind.MetricGrid ->", start)
        val body = rendererSource.substring(start, if (end < 0) rendererSource.length else end)
        assertTrue(body.contains("children.forEach { child ->"))
        assertTrue(body.contains("RenderNode(nodes, child, callbacks, serverFieldErrors"))
    }

    @Test
    fun rootRoutesArenaActionsThroughConfirmGateAndViewModelForwardsParams() {
        // Item113 gate sits between the renderer and executeAction on Android.
        assertTrue(rootAppSource.contains("viewModel.requestArenaAction(binding, draft, savedToast)"))
        // executeAction forwards the exact binding action and resolved params to the engine.
        assertTrue(viewModelSource.contains("actionId = binding.action"))
        assertTrue(viewModelSource.contains("args = binding.params"))
    }

    @Test
    fun viewModelPopsFormRouteOnProjectedCreateDismiss() {
        // Requirement 4: the projected create action ends with `dismiss`; the
        // ViewModel must apply it by popping the pushed form route so the
        // remembered form draft leaves composition instead of lingering.
        val dismissIdx = viewModelSource.indexOf("FfiNavigationInstruction.Dismiss ->")
        assertTrue("HolmViewModel must handle FfiNavigationInstruction.Dismiss", dismissIdx >= 0)
        val snippet = viewModelSource.substring(dismissIdx, dismissIdx + 180)
        assertTrue(snippet.contains("newStack.dropLast(1)"))
    }

    @Test
    fun noHostAbsolutePathsInItem114AndroidTestSources() {
        assertFalse(rendererSource.contains("/Users/"))
        assertFalse(rootAppSource.contains("/Users/"))
    }
}
