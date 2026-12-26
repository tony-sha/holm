package app.holm.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertSame
import org.junit.Test
import uniffi.holm_ffi.FfiFieldInputRole
import uniffi.holm_ffi.FfiFieldInputStyle
import uniffi.holm_ffi.FfiFieldType
import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiFlatResolvedNode
import uniffi.holm_ffi.FfiRefreshPolicy
import uniffi.holm_ffi.FfiResolvedArena

/**
 * Item 129 / R4-F02 + R4-F03: enum badge / picker display labels are localized in zh for
 * `daily_ledger` and AI-created islands, while canonical values (storage / selection) never change.
 */
class Item129EnumLocalizationTest {
    private fun node(id: String, kind: FfiFlatNodeKind) = FfiFlatResolvedNode(
        irNodeId = id,
        renderId = "r_$id",
        desktopColumn = null,
        kind = kind,
        childrenIndices = emptyList(),
        diffStatus = null,
        nodeStyle = null,
    )

    private fun arena(vararg kinds: FfiFlatNodeKind) = FfiResolvedArena(
        snapshotSeq = 1uL,
        refreshPolicy = FfiRefreshPolicy.ON_MUTATION_ONLY,
        rootIndex = 0u,
        nodes = kinds.mapIndexed { i, k -> node("n$i", k) },
        theme = null,
    )

    private fun row(badge: String?) = FfiFlatNodeKind.RecordRow(
        title = "午饭",
        subtitle = "餐饮 · any",
        trailing = "¥28",
        badge = badge,
        tone = null,
        progress = null,
        onTap = null,
    )

    @Test
    fun dailyLedgerChineseRowBadgeShowsExpenseIncomeLabels() {
        val localized = SeedLocalizationOverlay.localizedArena(
            arena(row("expense"), row("income")),
            islandId = "daily_ledger",
            isEnglish = false,
        )
        assertEquals("支出", (localized.nodes[0].kind as FfiFlatNodeKind.RecordRow).badge)
        assertEquals("收入", (localized.nodes[1].kind as FfiFlatNodeKind.RecordRow).badge)
        // Static zh copy of classic seeds is untouched.
        assertEquals("午饭", (localized.nodes[0].kind as FfiFlatNodeKind.RecordRow).title)
        assertEquals("餐饮 · any", (localized.nodes[0].kind as FfiFlatNodeKind.RecordRow).subtitle)
    }

    @Test
    fun aiIslandChineseBadgeMapsAnyAndMedium() {
        val localized = SeedLocalizationOverlay.localizedArena(
            arena(row("medium"), row("any"), row("custom_token")),
            islandId = "travel_wishes",
            isEnglish = false,
        )
        assertEquals("中", (localized.nodes[0].kind as FfiFlatNodeKind.RecordRow).badge)
        assertEquals("全年", (localized.nodes[1].kind as FfiFlatNodeKind.RecordRow).badge)
        assertEquals("custom_token", (localized.nodes[2].kind as FfiFlatNodeKind.RecordRow).badge)
        // Free-form text on non-built-in islands is never rewritten.
        assertEquals("餐饮 · any", (localized.nodes[0].kind as FfiFlatNodeKind.RecordRow).subtitle)
    }

    @Test
    fun aiIslandEnglishArenaIsReturnedUntouched() {
        val source = arena(row("medium"))
        assertSame(source, SeedLocalizationOverlay.localizedArena(source, "travel_wishes", isEnglish = true))
    }

    @Test
    fun genericTableCoversEveryContractedToken() {
        val expected = mapOf(
            "any" to "全年", "all" to "全部", "spring" to "春", "summer" to "夏", "autumn" to "秋",
            "winter" to "冬", "high" to "高", "medium" to "中", "low" to "低", "expense" to "支出",
            "income" to "收入", "pending" to "待处理", "reviewed" to "已复盘", "in_progress" to "进行中",
            "done" to "已完成", "completed" to "已完成", "cancelled" to "已取消", "active" to "进行中",
            "archived" to "已归档", "paused" to "已暂停", "todo" to "待办", "doing" to "进行中",
            "urgent" to "紧急", "normal" to "普通", "daily" to "每日", "weekly" to "每周",
            "monthly" to "每月", "yearly" to "每年", "yes" to "是", "no" to "否",
        )
        expected.forEach { (canonical, label) ->
            assertEquals(label, SeedLocalizationOverlay.localizedEnumDisplayValue(canonical, "my_ai_island", false))
            // English never rewrites AI-island canonical values.
            assertEquals(canonical, SeedLocalizationOverlay.localizedEnumDisplayValue(canonical, "my_ai_island", true))
        }
        assertEquals("whatever", SeedLocalizationOverlay.localizedEnumDisplayValue("whatever", "my_ai_island", false))
    }

    /** The helper used by `FormFieldInputRow` (ENUM branch) for both the field value and menu items. */
    @Test
    fun formFieldEnumDisplayLabelIsLocalizedButOptionsStayCanonical() {
        val spec = FfiFlatNodeKind.FieldInput(
            field = "kind",
            fieldType = FfiFieldType.ENUM,
            label = "类型",
            placeholder = null,
            required = true,
            min = null,
            max = null,
            enumValues = listOf("expense", "income"),
            enumLabels = emptyMap(),
            inputStyle = FfiFieldInputStyle.AUTO,
            role = FfiFieldInputRole.DEFAULT,
        )
        val options = spec.enumValues.orEmpty()
        // daily_ledger (built-in) and unknown/standalone (null island) both localize in zh.
        assertEquals(listOf("支出", "收入"), options.map { SeedLocalizationOverlay.enumOptionDisplayLabel(it, "daily_ledger", false) })
        assertEquals(listOf("支出", "收入"), options.map { SeedLocalizationOverlay.enumOptionDisplayLabel(it, null, false) })
        // AI island any/medium.
        assertEquals("全年", SeedLocalizationOverlay.enumOptionDisplayLabel("any", "travel_wishes", false))
        assertEquals("中", SeedLocalizationOverlay.enumOptionDisplayLabel("medium", "travel_wishes", false))
        // Selection / storage keeps the canonical option value (the Kotlin options list is untouched).
        assertEquals(listOf("expense", "income"), options)
        // English keeps canonical tokens for AI islands.
        assertEquals("medium", SeedLocalizationOverlay.enumOptionDisplayLabel("medium", "travel_wishes", true))
        assertNotNull(spec)
    }

    @Test
    fun builtInSeedChineseBehaviorUnchanged() {
        assertEquals("transfer", SeedLocalizationOverlay.localizedEnumDisplayValue("transfer", "daily_ledger", false))
        assertEquals("high", SeedLocalizationOverlay.localizedEnumDisplayValue("high", "habit_pulse", false))
        assertEquals("Expense", SeedLocalizationOverlay.localizedEnumDisplayValue("expense", "daily_ledger", true))
    }
}
