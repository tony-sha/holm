package app.holm.primitives

import android.app.Application
import android.content.pm.ActivityInfo
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextClearance
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ApplicationProvider
import app.holm.R
import app.holm.agent.AgentPendingImage
import app.holm.agent.SmartFormFillProvider
import app.holm.core.SeedLocalizationOverlay
import app.holm.ui.FormSubmitMeta
import app.holm.ui.HolmUiState
import app.holm.ui.RouteEntry
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.rules.TestRule
import org.junit.runner.RunWith
import org.junit.runners.model.Statement
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows
import org.robolectric.annotation.Config
import uniffi.holm_ffi.FfiActionBinding
import uniffi.holm_ffi.FfiButtonStyle
import uniffi.holm_ffi.FfiFieldInputRole
import uniffi.holm_ffi.FfiFieldInputStyle
import uniffi.holm_ffi.FfiFieldType
import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiFlatResolvedNode
import uniffi.holm_ffi.FfiFormMode
import uniffi.holm_ffi.FfiFormPresentation
import uniffi.holm_ffi.FfiHolmValue
import uniffi.holm_ffi.FfiPresentationMode
import uniffi.holm_ffi.FfiPromptStarterItem
import uniffi.holm_ffi.FfiRefreshPolicy
import uniffi.holm_ffi.FfiResolvedArena
import uniffi.holm_ffi.FfiSegmentedOption
import uniffi.holm_ffi.FfiSmartFormMode
import java.io.File
import java.util.Calendar
import java.util.Locale
import java.util.TimeZone

/**
 * Item 99 Stage 2B (`A10`–`A12` + Apple parity fixes) dedicated Android regression suite.
 *
 * Runs under both `testDebugUnitTest` and `testReleaseUnitTest` without loading host JNA native
 * libraries (`jna@aar` ships Android `.so` binaries only), while projecting real Stage 1
 * seed JSON contracts (`user_manual`, `caffeine_tracker`, `daily_ledger`, `object_afterlife`)
 * into [FfiResolvedArena] trees rendered by [ArenaRenderer].
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class, qualifiers = "w412dp-h1800dp")
class Item99CapturePackAndroidTest {

    private val registerHostActivityRule = TestRule { base, _ ->
        object : Statement() {
            override fun evaluate() {
                val app = ApplicationProvider.getApplicationContext<Application>()
                val info = ActivityInfo().apply {
                    name = ComponentActivity::class.java.name
                    packageName = app.packageName
                    theme = android.R.style.Theme_Material_Light_NoActionBar
                }
                Shadows.shadowOf(app.packageManager).addOrUpdateActivity(info)
                base.evaluate()
            }
        }
    }

    private val composeTestRule = createComposeRule()

    @get:Rule
    val ruleChain: RuleChain = RuleChain.outerRule(registerHostActivityRule).around(composeTestRule)

    private var savedLocale: Locale = Locale.getDefault()

    @Before
    fun pinChineseLocale() {
        savedLocale = Locale.getDefault()
        Locale.setDefault(Locale.SIMPLIFIED_CHINESE)
    }

    @After
    fun restoreLocale() {
        Locale.setDefault(savedLocale)
    }

    companion object {
        private const val NOW_MS = 1_767_225_600_000L

        private val MIN_JPEG_BYTES = byteArrayOf(
            0xFF.toByte(), 0xD8.toByte(), 0xFF.toByte(), 0xE0.toByte(),
            0x00, 0x10, 'J'.code.toByte(), 'F'.code.toByte(), 'I'.code.toByte(), 'F'.code.toByte(), 0x00, 0x01,
        )

        private fun resolveRepoRoot(): File {
            var dir: File? = File(System.getProperty("user.dir") ?: ".").canonicalFile
            repeat(6) {
                if (dir != null && File(dir, "seeds/user_manual.json").isFile) {
                    return dir!!
                }
                dir = dir?.parentFile
            }
            error("Unable to locate repository root containing seeds/user_manual.json")
        }

        private fun loadSeedJsonObject(fileName: String): JSONObject =
            JSONObject(File(resolveRepoRoot(), "seeds/$fileName").readText(Charsets.UTF_8))
    }

    // -----------------------------------------------------------------------
    // Pure JVM Seed JSON -> FfiResolvedArena Projector (mirrors Stage 1 Rust resolver)
    // -----------------------------------------------------------------------

    private data class StoredRecord(
        val id: String,
        val fields: LinkedHashMap<String, FfiHolmValue>,
    )

    private class SeedProjector(private val seed: JSONObject) {
        val primaryEntityId: String = seed
            .getJSONObject("schema")
            .getJSONObject("entities")
            .keys()
            .next()

        private fun entitySchema(entity: String): JSONObject =
            seed.getJSONObject("schema").getJSONObject("entities").getJSONObject(entity)

        fun systemFieldsFor(entity: String): List<String> {
            val fieldsObj = entitySchema(entity).getJSONObject("fields")
            val out = mutableListOf<String>()
            for (k in fieldsObj.keys()) {
                if (fieldsObj.getJSONObject(k).optBoolean("system", false)) {
                    out.add(k)
                }
            }
            return out
        }

        fun fieldDefaultsFor(entity: String): Map<String, FfiHolmValue> {
            val fieldsObj = entitySchema(entity).getJSONObject("fields")
            val out = LinkedHashMap<String, FfiHolmValue>()
            for (k in fieldsObj.keys()) {
                val f = fieldsObj.getJSONObject(k)
                if (f.optBoolean("system", false) || !f.has("default")) continue
                jsonToHolmValue(f.opt("default"))?.let { out[k] = it }
            }
            return out
        }

        fun projectView(
            viewId: String,
            recordsByEntity: Map<String, List<StoredRecord>> = emptyMap(),
            viewState: Map<String, FfiHolmValue> = emptyMap(),
            editRecord: StoredRecord? = null,
        ): FfiResolvedArena {
            val viewJson = seed.getJSONObject("views").getJSONObject(viewId)
            val nodes = mutableListOf<FfiFlatResolvedNode>()
            val rootIdx = appendNode(viewJson, nodes, recordsByEntity, viewState, editRecord)
            return FfiResolvedArena(
                snapshotSeq = 1uL,
                refreshPolicy = FfiRefreshPolicy.ON_MUTATION_ONLY,
                rootIndex = rootIdx,
                nodes = nodes,
                theme = null,
            )
        }

        private fun appendNode(
            nodeJson: JSONObject,
            nodes: MutableList<FfiFlatResolvedNode>,
            recordsByEntity: Map<String, List<StoredRecord>>,
            viewState: Map<String, FfiHolmValue>,
            editRecord: StoredRecord?,
            enclosingFormEntity: String? = null,
        ): UInt {
            val myIndex = nodes.size.toUInt()
            // Reserve slot first so parent index precedes children.
            nodes.add(
                FfiFlatResolvedNode(
                    irNodeId = "",
                    renderId = "",
                    desktopColumn = null,
                    kind = FfiFlatNodeKind.Text(content = "", style = null, tone = null),
                    childrenIndices = emptyList(),
                    diffStatus = null,
                    nodeStyle = null,
                ),
            )

            val id = nodeJson.optString("id", "node_$myIndex")
            val type = nodeJson.getString("type")
            val childIndices = mutableListOf<UInt>()

            fun projectChildren(arr: JSONArray?, formEntity: String? = enclosingFormEntity) {
                if (arr == null) return
                for (i in 0 until arr.length()) {
                    val childObj = arr.optJSONObject(i) ?: continue
                    val childType = childObj.optString("type")
                    if (childType in SUPPORTED_NODE_TYPES) {
                        childIndices.add(
                            appendNode(childObj, nodes, recordsByEntity, viewState, editRecord, formEntity),
                        )
                    }
                }
            }

            val kind: FfiFlatNodeKind = when (type) {
                "page" -> {
                    val toolbarIndices = mutableListOf<UInt>()
                    val tbArr = nodeJson.optJSONArray("toolbar")
                    if (tbArr != null) {
                        for (i in 0 until tbArr.length()) {
                            val tbObj = tbArr.optJSONObject(i) ?: continue
                            if (tbObj.optString("type") in SUPPORTED_NODE_TYPES) {
                                toolbarIndices.add(
                                    appendNode(tbObj, nodes, recordsByEntity, viewState, editRecord),
                                )
                            }
                        }
                    }
                    projectChildren(nodeJson.optJSONArray("children"))
                    FfiFlatNodeKind.Page(
                        title = nodeJson.optString("title", ""),
                        subtitle = nodeJson.optString("subtitle").takeIf { it.isNotEmpty() },
                        desktopLayout = null,
                        toolbarIndices = toolbarIndices,
                        archetype = null,
                        layoutExplicit = false,
                    )
                }

                "section" -> {
                    projectChildren(nodeJson.optJSONArray("children"))
                    FfiFlatNodeKind.Section(
                        title = nodeJson.optString("title").takeIf { it.isNotEmpty() },
                        subtitle = nodeJson.optString("subtitle").takeIf { it.isNotEmpty() },
                    )
                }

                "action_chips" -> {
                    projectChildren(nodeJson.optJSONArray("children"))
                    val customFormIdx = nodeJson.optJSONObject("custom_form")?.let { cf ->
                        appendNode(cf, nodes, recordsByEntity, viewState, editRecord)
                    }
                    FfiFlatNodeKind.ActionChips(
                        customLabel = nodeJson.optString("custom_label").takeIf { it.isNotEmpty() },
                        customFormNodeIndex = customFormIdx,
                    )
                }

                "chip_item" -> {
                    val actionObj = nodeJson.optJSONObject("action")
                    FfiFlatNodeKind.ChipItem(
                        label = nodeJson.optString("label", ""),
                        icon = nodeJson.optString("icon").takeIf { it.isNotEmpty() },
                        active = false,
                        tone = null,
                        action = parseActionBinding(actionObj),
                    )
                }

                "icon_button" -> {
                    FfiFlatNodeKind.IconButton(
                        icon = nodeJson.optString("icon", "plus"),
                        label = nodeJson.optString("label", ""),
                        disabled = false,
                        shortcut = null,
                        action = parseActionBinding(nodeJson.optJSONObject("action")),
                    )
                }

                "button" -> {
                    FfiFlatNodeKind.Button(
                        label = nodeJson.optString("label", ""),
                        icon = nodeJson.optString("icon").takeIf { it.isNotEmpty() },
                        style = FfiButtonStyle.PRIMARY,
                        disabled = false,
                        shortcut = null,
                        action = parseActionBinding(nodeJson.optJSONObject("action")),
                    )
                }

                "search_bar" -> {
                    val sk = nodeJson.getString("state_key")
                    val cur = (viewState[sk] as? FfiHolmValue.Text)?.value.orEmpty()
                    FfiFlatNodeKind.SearchBar(
                        stateKey = sk,
                        placeholder = nodeJson.optString("placeholder").takeIf { it.isNotEmpty() },
                        currentValue = cur,
                    )
                }

                "segmented_control" -> {
                    val sk = nodeJson.getString("state_key")
                    val optsArr = nodeJson.getJSONArray("options")
                    val opts = (0 until optsArr.length()).map { idx ->
                        val o = optsArr.getJSONObject(idx)
                        FfiSegmentedOption(value = o.getString("value"), label = o.getString("label"), icon = null)
                    }
                    val cur = (viewState[sk] as? FfiHolmValue.Text)?.value ?: opts.firstOrNull()?.value.orEmpty()
                    FfiFlatNodeKind.SegmentedControl(
                        stateKey = sk,
                        label = nodeJson.optString("label").takeIf { it.isNotEmpty() },
                        currentValue = cur,
                        options = opts,
                    )
                }

                "form" -> {
                    val entity = nodeJson.getString("entity")
                    val mode = if (nodeJson.optString("mode") == "edit") FfiFormMode.EDIT else FfiFormMode.CREATE
                    projectChildren(nodeJson.optJSONArray("children"), formEntity = entity)
                    val pres = when (nodeJson.optString("presentation", "compact")) {
                        "inline_composer" -> FfiFormPresentation.INLINE_COMPOSER
                        "natural_draft" -> FfiFormPresentation.NATURAL_DRAFT
                        else -> FfiFormPresentation.COMPACT
                    }
                    val samplePrompts = mutableListOf<String>()
                    nodeJson.optJSONArray("sample_prompts")?.let { arr ->
                        for (i in 0 until arr.length()) {
                            samplePrompts.add(arr.getString(i))
                        }
                    }
                    val sysFields = systemFieldsFor(entity)
                    val initVals = if (mode == FfiFormMode.EDIT && editRecord != null) {
                        editRecord.fields
                    } else {
                        emptyMap()
                    }
                    FfiFlatNodeKind.Form(
                        entity = entity,
                        mode = mode,
                        recordId = editRecord?.id,
                        submitAction = nodeJson.getString("submit_action"),
                        submitLabel = nodeJson.optString("submit_label").takeIf { it.isNotEmpty() },
                        initialValues = initVals,
                        fieldDefaults = fieldDefaultsFor(entity),
                        presentation = pres,
                        collapsible = nodeJson.optBoolean("collapsible", false),
                        triggerLabel = nodeJson.optString("trigger_label").takeIf { it.isNotEmpty() },
                        aiAssistLabel = nodeJson.optString("ai_assist_label").takeIf { it.isNotEmpty() },
                        samplePrompts = samplePrompts,
                        systemFields = sysFields,
                    )
                }

                "field_input" -> {
                    val fieldName = nodeJson.getString("field")
                    val fSchema = enclosingFormEntity?.let { ent ->
                        entitySchema(ent).getJSONObject("fields").optJSONObject(fieldName)
                    }
                    val fieldType = when (fSchema?.optString("field_type")) {
                        "number" -> FfiFieldType.NUMBER
                        "enum" -> FfiFieldType.ENUM
                        "bool" -> FfiFieldType.BOOL
                        "timestamp" -> FfiFieldType.TIMESTAMP
                        else -> FfiFieldType.TEXT
                    }
                    val enumValues = fSchema?.optJSONArray("enum_values")?.let { arr ->
                        (0 until arr.length()).map { arr.getString(it) }
                    }
                    val enumLabels = LinkedHashMap<String, String>()
                    fSchema?.optJSONObject("enum_labels")?.let { lObj ->
                        for (k in lObj.keys()) {
                            enumLabels[k] = lObj.getString(k)
                        }
                    }
                    val style = when (nodeJson.optString("input_style", "auto")) {
                        "text" -> FfiFieldInputStyle.TEXT
                        "multiline" -> FfiFieldInputStyle.MULTILINE
                        "segmented" -> FfiFieldInputStyle.SEGMENTED
                        "pills" -> FfiFieldInputStyle.PILLS
                        "dropdown" -> FfiFieldInputStyle.DROPDOWN
                        else -> FfiFieldInputStyle.AUTO
                    }
                    val role = when (nodeJson.optString("role", "default")) {
                        "title" -> FfiFieldInputRole.TITLE
                        "body" -> FfiFieldInputRole.BODY
                        "meta" -> FfiFieldInputRole.META
                        else -> FfiFieldInputRole.DEFAULT
                    }
                    FfiFlatNodeKind.FieldInput(
                        field = fieldName,
                        label = nodeJson.getString("label"),
                        placeholder = nodeJson.optString("placeholder").takeIf { it.isNotEmpty() },
                        required = fSchema?.optBoolean("required", false) ?: false,
                        fieldType = fieldType,
                        enumValues = enumValues,
                        min = if (fSchema?.has("min") == true) fSchema.getDouble("min") else null,
                        max = if (fSchema?.has("max") == true) fSchema.getDouble("max") else null,
                        enumLabels = enumLabels,
                        inputStyle = style,
                        role = role,
                    )
                }

                "list" -> {
                    val queryName = nodeJson.getString("data").removePrefix("queries.")
                    val queryJson = seed.getJSONObject("queries").getJSONObject(queryName)
                    val entity = queryJson.getString("entity")
                    val allEntityRecords = recordsByEntity[entity].orEmpty()
                    val unfilteredCount = allEntityRecords.size.toUInt()

                    val filterKey = nodeJson.optString("sortable_filter_state_key").takeIf { it.isNotEmpty() }
                    val filterVal = filterKey?.let { (viewState[it] as? FfiHolmValue.Text)?.value } ?: "all"
                    val isFilterActive = filterVal.isNotBlank() && filterVal != "all"

                    val filteredRecords = allEntityRecords.filter { rec ->
                        if (!isFilterActive) {
                            true
                        } else if (entity == "manual_chapter" && filterKey == "audience_view") {
                            val aud = HolmFormHelpers.valueAsText(rec.fields["audience"]).ifBlank { "both" }
                            aud == "both" || aud == filterVal
                        } else {
                            true
                        }
                    }.let { list ->
                        val sortField = nodeJson.optString("sort_field").takeIf { it.isNotEmpty() }
                        if (sortField != null) {
                            list.sortedBy { rec ->
                                when (val v = rec.fields[sortField]) {
                                    is FfiHolmValue.Float -> v.value
                                    is FfiHolmValue.Int -> v.value.toDouble()
                                    else -> Double.MAX_VALUE
                                }
                            }
                        } else {
                            list
                        }
                    }

                    val rowIds = mutableListOf<String>()
                    val deleteActions = mutableListOf<FfiActionBinding?>()
                    if (filteredRecords.isEmpty()) {
                        nodeJson.optJSONObject("empty_state")?.let { emptyObj ->
                            childIndices.add(appendNode(emptyObj, nodes, recordsByEntity, viewState, editRecord))
                        }
                    } else {
                        for (rec in filteredRecords) {
                            rowIds.add(rec.id)
                            val rowIdx = nodes.size.toUInt()
                            val title = HolmFormHelpers.valueAsText(rec.fields["title"])
                                .ifBlank { HolmFormHelpers.valueAsText(rec.fields["drink"]) }
                            val sub = HolmFormHelpers.valueAsText(rec.fields["body"])
                                .ifBlank { HolmFormHelpers.valueAsText(rec.fields["category"]) }
                            nodes.add(
                                FfiFlatResolvedNode(
                                    irNodeId = "row_${rec.id}",
                                    renderId = "row_${rec.id}",
                                    desktopColumn = null,
                                    kind = FfiFlatNodeKind.RecordRow(
                                        title = title,
                                        subtitle = sub.takeIf { it.isNotEmpty() },
                                        trailing = null,
                                        badge = null,
                                        tone = null,
                                        progress = null,
                                        onTap = null,
                                    ),
                                    childrenIndices = emptyList(),
                                    diffStatus = null,
                                    nodeStyle = null,
                                ),
                            )
                            childIndices.add(rowIdx)
                            deleteActions.add(null)
                        }
                    }

                    val sortable = nodeJson.optBoolean("sortable", false)
                    val sortField = nodeJson.optString("sort_field").takeIf { it.isNotEmpty() }
                    FfiFlatNodeKind.List(
                        isEmpty = filteredRecords.isEmpty(),
                        onDeleteActions = deleteActions,
                        sortable = sortable,
                        sortField = if (sortable) sortField else null,
                        sortEntity = if (sortable) entity else null,
                        rowRecordIds = rowIds,
                        reorderDisabledReason = if (sortable && isFilterActive) "filtered" else null,
                        unfilteredTotalCount = unfilteredCount,
                    )
                }

                "empty_state" -> {
                    val starters = mutableListOf<FfiPromptStarterItem>()
                    nodeJson.optJSONArray("starter_prompts")?.let { arr ->
                        for (i in 0 until arr.length()) {
                            val sp = arr.getJSONObject(i)
                            starters.add(
                                FfiPromptStarterItem(
                                    id = sp.getString("id"),
                                    title = sp.getString("title"),
                                    hint = sp.optString("hint").takeIf { it.isNotEmpty() },
                                    badge = sp.optString("badge").takeIf { it.isNotEmpty() },
                                    prefillJson = sp.optJSONObject("prefill")?.toString() ?: "{}",
                                    targetFormId = sp.optString("target_form_id").takeIf { it.isNotEmpty() },
                                ),
                            )
                        }
                    }
                    FfiFlatNodeKind.EmptyState(
                        icon = nodeJson.optString("icon", "tray"),
                        title = nodeJson.optString("title", ""),
                        subtitle = nodeJson.optString("subtitle").takeIf { it.isNotEmpty() },
                        actionLabel = nodeJson.optString("action_label").takeIf { it.isNotEmpty() },
                        action = nodeJson.optJSONObject("action")?.let(::parseActionBinding),
                        starterPrompts = starters,
                    )
                }

                else -> FfiFlatNodeKind.Text(
                    content = nodeJson.optString("content", ""),
                    style = null,
                    tone = null,
                )
            }

            nodes[myIndex.toInt()] = FfiFlatResolvedNode(
                irNodeId = id,
                renderId = id,
                desktopColumn = null,
                kind = kind,
                childrenIndices = childIndices,
                diffStatus = null,
                nodeStyle = null,
            )
            return myIndex
        }

        private fun parseActionBinding(obj: JSONObject?): FfiActionBinding =
            FfiActionBinding(
                action = obj?.optString("action", "noop") ?: "noop",
                params = emptyMap(),
                confirm = null,
            )

        private fun jsonToHolmValue(raw: Any?): FfiHolmValue? = when (raw) {
            null, JSONObject.NULL -> null
            is Boolean -> FfiHolmValue.Bool(raw)
            is Int -> FfiHolmValue.Int(raw.toLong())
            is Long -> FfiHolmValue.Int(raw)
            is Double -> if (raw % 1.0 == 0.0) FfiHolmValue.Int(raw.toLong()) else FfiHolmValue.Float(raw)
            is String -> FfiHolmValue.Text(raw)
            else -> null
        }

        companion object {
            private val SUPPORTED_NODE_TYPES = setOf(
                "page", "section", "action_chips", "chip_item", "icon_button",
                "button", "search_bar", "segmented_control", "form", "field_input",
                "list", "empty_state", "text",
            )
        }
    }

    /**
     * Deterministic offline smart-form fill provider mirroring Stage 1 `smart_form.rs`
     * (`extract_smart_form_offline`: 14-char title inference, keyword enum matching,
     * `"地铁 6 交通"` token extraction, and non-default field protection).
     */
    private fun buildDeterministicOfflineSmartFillProvider(): SmartFormFillProvider =
        SmartFormFillProvider(
            isModelConfigured = false,
            onOpenModelSettings = {},
            fill = { entity, _, userText, currentValues, _ ->
                val fields = LinkedHashMap<String, FfiHolmValue>()
                val sources = LinkedHashMap<String, FormFieldProvenance>()
                val trimmed = userText.trim()

                when (entity) {
                    "manual_chapter" -> {
                        if (!currentValues.containsKey("title") && trimmed.isNotEmpty()) {
                            fields["title"] = FfiHolmValue.Text(HolmFormHelpers.deriveTitleFromBody(trimmed, 14))
                            sources["title"] = FormFieldProvenance.ESTIMATED
                        }
                        if (!currentValues.containsKey("chapter")) {
                            val inferred = when {
                                listOf("沟通", "文字", "同步", "文档", "反馈", "会议").any { trimmed.contains(it) } -> "communication"
                                listOf("专注", "静音", "打扰", "深度").any { trimmed.contains(it) } -> "focus"
                                listOf("充电", "恢复", "独处", "休息").any { trimmed.contains(it) } -> "recharge"
                                else -> "rhythm"
                            }
                            fields["chapter"] = FfiHolmValue.Text(inferred)
                            sources["chapter"] = FormFieldProvenance.ESTIMATED
                        }
                    }

                    "transaction" -> {
                        val categories = listOf("餐饮", "交通", "居住", "购物", "娱乐", "薪资", "其他")
                        val matchedCat = categories.firstOrNull { trimmed.contains(it) }
                            ?: when {
                                listOf("地铁", "打车", "公交", "高铁").any { trimmed.contains(it) } -> "交通"
                                listOf("午饭", "午餐", "咖啡", "晚饭").any { trimmed.contains(it) } -> "餐饮"
                                else -> null
                            }
                        if (matchedCat != null && !currentValues.containsKey("category")) {
                            fields["category"] = FfiHolmValue.Text(matchedCat)
                            sources["category"] = FormFieldProvenance.EXTRACTED
                        }
                        val numMatch = Regex("\\d+(?:\\.\\d+)?").find(trimmed)?.value?.toDoubleOrNull()
                        if (numMatch != null && !currentValues.containsKey("amount")) {
                            fields["amount"] = if (numMatch % 1.0 == 0.0) {
                                FfiHolmValue.Int(numMatch.toLong())
                            } else {
                                FfiHolmValue.Float(numMatch)
                            }
                            sources["amount"] = FormFieldProvenance.EXTRACTED
                        }
                        if (!currentValues.containsKey("title")) {
                            var cleanTitle = trimmed
                            if (numMatch != null) {
                                cleanTitle = cleanTitle.replaceFirst(Regex("\\d+(?:\\.\\d+)?"), " ")
                            }
                            categories.forEach { cat -> cleanTitle = cleanTitle.replace(cat, " ") }
                            val finalTitle = cleanTitle.trim().split(Regex("\\s+")).firstOrNull()?.takeIf { it.isNotBlank() }
                                ?: trimmed
                            if (finalTitle.isNotEmpty()) {
                                fields["title"] = FfiHolmValue.Text(finalTitle)
                                sources["title"] = FormFieldProvenance.EXTRACTED
                            }
                        }
                        if (!currentValues.containsKey("kind")) {
                            val inferredKind = if (matchedCat == "薪资") "income" else "expense"
                            fields["kind"] = FfiHolmValue.Text(inferredKind)
                            sources["kind"] = FormFieldProvenance.ESTIMATED
                        }
                    }
                }

                SmartFormFillOutcome(
                    fields = fields,
                    sources = sources,
                    estimationNotes = emptyMap(),
                    quickAdjustments = emptyList(),
                    diagnostics = emptyList(),
                    isOfflineFallback = true,
                )
            },
        )

    // -----------------------------------------------------------------------
    // 1. A10.2 & A10.3: DEFAULT Provenance Overwrite + Strip `systemFields`
    // -----------------------------------------------------------------------

    @Test
    fun a10_defaultEnumIsOverwritableByAiWhileManualFieldsStayProtectedAndSystemFieldsAreStripped() {
        val ledgerForm = FfiFlatNodeKind.Form(
            entity = "transaction",
            mode = FfiFormMode.CREATE,
            recordId = null,
            submitAction = "create_tx",
            submitLabel = "记一笔",
            initialValues = mapOf("created_at" to FfiHolmValue.TimestampMs(111L)),
            fieldDefaults = mapOf(
                "kind" to FfiHolmValue.Text("expense"),
                "category" to FfiHolmValue.Text("餐饮"),
                "order_idx" to FfiHolmValue.Int(99L),
            ),
            presentation = FfiFormPresentation.COMPACT,
            collapsible = false,
            triggerLabel = null,
            aiAssistLabel = null,
            samplePrompts = emptyList(),
            systemFields = listOf("order_idx", "created_at", "updated_at"),
        )
        val specs = listOf(
            FormFieldSpec("title", FfiFieldType.TEXT, "项目", required = true, min = null, max = null, enumValues = null),
            FormFieldSpec("amount", FfiFieldType.NUMBER, "金额", required = true, min = 0.01, max = 1e6, enumValues = null),
            FormFieldSpec("kind", FfiFieldType.ENUM, "类型", required = true, min = null, max = null, enumValues = listOf("expense", "income")),
            FormFieldSpec("category", FfiFieldType.ENUM, "分类", required = true, min = null, max = null, enumValues = listOf("餐饮", "交通", "购物")),
            FormFieldSpec("note", FfiFieldType.TEXT, "备注", required = false, min = null, max = null, enumValues = null),
        )

        val (initialDraft, initialSources) = HolmFormHelpers.buildInitialFormDraftWithSources(ledgerForm, specs, NOW_MS)
        assertFalse("system field order_idx must be stripped", initialDraft.containsKey("order_idx"))
        assertFalse("system field created_at must be stripped", initialDraft.containsKey("created_at"))
        assertEquals(FormFieldProvenance.DEFAULT, initialSources["category"])
        assertEquals(FormFieldProvenance.DEFAULT, initialSources["kind"])

        // Untouched DEFAULT fields must be excluded from visibleNonDefaultValues sent to smart_form.
        assertTrue(
            HolmFormHelpers.visibleNonDefaultValues(initialDraft, initialSources, ledgerForm.systemFields).isEmpty(),
        )

        // Simulate user manually typing a note while leaving category at DEFAULT "餐饮".
        val draftWithManualNote = LinkedHashMap(initialDraft).apply {
            put("note", FfiHolmValue.Text("手写出差备注"))
        }
        val sourcesWithManualNote = LinkedHashMap(initialSources).apply {
            put("note", FormFieldProvenance.MANUAL)
        }

        // AI / offline parse of "地铁 6 交通" returns title="地铁", amount=6, category="交通", note="AI试图覆盖" + order_idx=77.
        val aiOutcome = SmartFormFillOutcome(
            fields = mapOf(
                "title" to FfiHolmValue.Text("地铁"),
                "amount" to FfiHolmValue.Int(6L),
                "category" to FfiHolmValue.Text("交通"),
                "note" to FfiHolmValue.Text("AI试图覆盖"),
                "order_idx" to FfiHolmValue.Int(77L),
            ),
            sources = mapOf(
                "title" to FormFieldProvenance.EXTRACTED,
                "amount" to FormFieldProvenance.EXTRACTED,
                "category" to FormFieldProvenance.ESTIMATED,
                "note" to FormFieldProvenance.EXTRACTED,
            ),
            estimationNotes = emptyMap(),
            quickAdjustments = emptyList(),
            diagnostics = emptyList(),
            isOfflineFallback = true,
        )

        val (mergedDraft, mergedSources, newlyFilled, _) = HolmFormHelpers.applySmartFormFill(
            currentDraft = draftWithManualNote,
            currentSources = sourcesWithManualNote,
            currentNotes = emptyMap(),
            currentAdjustments = emptyList(),
            outcome = aiOutcome,
            systemFields = ledgerForm.systemFields,
        )

        // DEFAULT "餐饮" MUST be overwritten to "交通"!
        assertEquals(FfiHolmValue.Text("交通"), mergedDraft["category"])
        assertEquals(FormFieldProvenance.ESTIMATED, mergedSources["category"])
        // Both EXTRACTED and ESTIMATED newly changed fields trigger the 1.2s green shimmer.
        assertEquals(setOf("title", "amount", "category"), newlyFilled)
        // MANUAL note MUST stay strictly protected!
        assertEquals(FfiHolmValue.Text("手写出差备注"), mergedDraft["note"])
        assertEquals(FormFieldProvenance.MANUAL, mergedSources["note"])
        // System fields MUST never enter mergedDraft or validated payload!
        assertFalse(mergedDraft.containsKey("order_idx"))

        val pollutedDraft = mergedDraft + mapOf(
            "order_idx" to FfiHolmValue.Int(99L),
            "updated_at" to FfiHolmValue.TimestampMs(999L),
        )
        val validation = HolmFormHelpers.validateFormDraft(pollutedDraft, ledgerForm, specs, NOW_MS, isChinese = true)
        assertTrue(validation is FormValidationResult.Valid)
        val payload = (validation as FormValidationResult.Valid).payload
        assertFalse(payload.containsKey("order_idx"))
        assertFalse(payload.containsKey("created_at"))
        assertFalse(payload.containsKey("updated_at"))
        assertEquals(FfiHolmValue.Text("交通"), payload["category"])
    }

    // -----------------------------------------------------------------------
    // 2. A10.4: Home Primary Form Heuristic (`PrimaryFormResolver`)
    // -----------------------------------------------------------------------

    @Test
    fun a10_primaryFormResolverProtectsAgainstInlineAndCustomFormHijacking() {
        val projector = SeedProjector(loadSeedJsonObject("object_afterlife.json"))
        val homeArena = projector.projectView("home")
        // object_afterlife home has `care_natural_draft` (entity = "care_log"), while primary entity is "object_item".
        assertEquals("object_item", projector.primaryEntityId)
        assertEquals(
            "object_item",
            PrimaryFormResolver.resolveMarkdownSyncEntity(homeArena, projector.primaryEntityId),
        )

        // When a COMPACT Create form coexists with an InlineComposer / CustomForm for the same entity,
        // resolveQuickCaptureForm must prefer the full COMPACT Create form.
        fun formNode(id: String, pres: FfiFormPresentation, action: String) = FfiFlatResolvedNode(
            irNodeId = id,
            renderId = id,
            desktopColumn = null,
            kind = FfiFlatNodeKind.Form(
                entity = "entry",
                mode = FfiFormMode.CREATE,
                recordId = null,
                submitAction = action,
                submitLabel = "Save",
                initialValues = emptyMap(),
                fieldDefaults = emptyMap(),
                presentation = pres,
                collapsible = false,
                triggerLabel = null,
                aiAssistLabel = null,
                samplePrompts = emptyList(),
                systemFields = emptyList(),
            ),
            childrenIndices = emptyList(),
            diffStatus = null,
            nodeStyle = null,
        )
        val chipsNode = FfiFlatResolvedNode(
            irNodeId = "chips",
            renderId = "chips",
            desktopColumn = null,
            kind = FfiFlatNodeKind.ActionChips(customLabel = "+ 自定义", customFormNodeIndex = 1u),
            childrenIndices = emptyList(),
            diffStatus = null,
            nodeStyle = null,
        )
        val syntheticArena = FfiResolvedArena(
            snapshotSeq = 1uL,
            refreshPolicy = FfiRefreshPolicy.ON_MUTATION_ONLY,
            rootIndex = 0u,
            nodes = listOf(
                chipsNode,
                formNode("custom_f", FfiFormPresentation.COMPACT, "quick_custom_entry"),
                formNode("inline_f", FfiFormPresentation.INLINE_COMPOSER, "inline_create_entry"),
                formNode("main_f", FfiFormPresentation.COMPACT, "full_create_entry"),
            ),
            theme = null,
        )
        val chosen = PrimaryFormResolver.resolveQuickCaptureForm(syntheticArena, "entry")
        assertNotNull(chosen)
        assertEquals("full_create_entry", chosen!!.submitAction)
    }

    // -----------------------------------------------------------------------
    // 3. A10.6: `user_manual.audience` EN/ZH + FFI `enumLabels` Priority
    // -----------------------------------------------------------------------

    @Test
    fun a10_enumLocalizationCoversUserManualAudienceAndHonorsEnZhPriority() {
        val zhSeedLabels = mapOf(
            "both" to "全部可见",
            "self" to "仅自己",
            "partner" to "给协作者",
        )
        // Chinese mode consumes FFI enumLabels (and SeedLocalizationOverlay fallback when empty).
        assertEquals("全部可见", SeedLocalizationOverlay.enumOptionDisplayLabel("both", "user_manual", false, zhSeedLabels))
        assertEquals("仅自己", SeedLocalizationOverlay.enumOptionDisplayLabel("self", "user_manual", false, emptyMap()))
        assertEquals("给协作者", SeedLocalizationOverlay.enumOptionDisplayLabel("partner", "user_manual", false, emptyMap()))

        // English mode on built-in seeds prioritizes English overlay over Chinese seed JSON enumLabels!
        assertEquals("Everyone", SeedLocalizationOverlay.enumOptionDisplayLabel("both", "user_manual", true, zhSeedLabels))
        assertEquals("Just Me", SeedLocalizationOverlay.enumOptionDisplayLabel("self", "user_manual", true, zhSeedLabels))
        assertEquals("Collaborators", SeedLocalizationOverlay.enumOptionDisplayLabel("partner", "user_manual", true, zhSeedLabels))
        assertEquals(
            "Dining",
            SeedLocalizationOverlay.enumOptionDisplayLabel("餐饮", "daily_ledger", true, mapOf("餐饮" to "餐饮")),
        )

        // Non-seed AI islands prioritize FFI enumLabels in both locales.
        assertEquals(
            "清晨时段",
            SeedLocalizationOverlay.enumOptionDisplayLabel("morning_slot", "my_ai_island", false, mapOf("morning_slot" to "清晨时段")),
        )
        assertEquals(
            "Morning Slot",
            SeedLocalizationOverlay.enumOptionDisplayLabel("morning_slot", "my_ai_island", true, mapOf("morning_slot" to "Morning Slot")),
        )

        // Verify localizedArena translates new Stage 1 seed copy in English mode.
        val projector = SeedProjector(loadSeedJsonObject("user_manual.json"))
        val rawHome = projector.projectView("home")
        val enArena = SeedLocalizationOverlay.localizedArena(rawHome, "user_manual", isEnglish = true)
        val composer = enArena.nodes.first { it.irNodeId == "inline_chapter_composer" }.kind as FfiFlatNodeKind.Form
        assertEquals("+ New Chapter", composer.triggerLabel)
        assertEquals("Suggest Title & Category", composer.aiAssistLabel)
        val empty = enArena.nodes.first { it.irNodeId == "um_empty_chapters" }.kind as FfiFlatNodeKind.EmptyState
        assertEquals("Daily Rhythm", empty.starterPrompts.first().badge)
        assertEquals("When my energy peaks", empty.starterPrompts.first().title)
    }

    // -----------------------------------------------------------------------
    // 4. A10.7 / E2E-1: QuickActionBar Inline Custom Form (`caffeine_tracker.json`)
    // -----------------------------------------------------------------------

    @Test
    fun e2e1_quickActionBarTogglesInlineCustomFormRejectsInvalidAndSavesValid() {
        val projector = SeedProjector(loadSeedJsonObject("caffeine_tracker.json"))
        val savedEntries = mutableListOf<StoredRecord>()
        var latestArena by mutableStateOf(projector.projectView("home"))
        var serverErrors by mutableStateOf(emptyMap<String, String>())
        val draftStore = FormDraftStore()

        composeTestRule.setContent {
            MaterialTheme {
                Box(modifier = Modifier.fillMaxWidth().requiredWidth(393.dp)) {
                    ArenaRenderer(
                        arena = latestArena,
                        serverFieldErrors = serverErrors,
                        callbacks = ArenaCallbacks(
                            onAction = { _, _ -> },
                            onFormSubmit = { binding, draft, meta ->
                                assertEquals("quick_custom_entry", binding.action)
                                val mg = when (val raw = draft["mg"]) {
                                    is FfiHolmValue.Int -> raw.value.toDouble()
                                    is FfiHolmValue.Float -> raw.value
                                    else -> 0.0
                                }
                                if (mg <= 0.0) {
                                    serverErrors = mapOf("mg" to "请填写大于 0 的咖啡因毫克数")
                                    meta.onCompleted?.invoke(false)
                                } else {
                                    serverErrors = emptyMap()
                                    val drink = HolmFormHelpers.valueAsText(draft["drink"]).ifBlank { "自定义饮品" }
                                    savedEntries.add(
                                        StoredRecord(
                                            id = "rec_${savedEntries.size + 1}",
                                            fields = linkedMapOf(
                                                "drink" to FfiHolmValue.Text(drink),
                                                "mg" to FfiHolmValue.Float(mg),
                                            ),
                                        ),
                                    )
                                    draftStore.clearDraft(meta.formKey)
                                    latestArena = projector.projectView(
                                        viewId = "home",
                                        recordsByEntity = mapOf("entry" to savedEntries.toList()),
                                    )
                                    meta.onCompleted?.invoke(true)
                                }
                            },
                            onStateChange = { _, _ -> },
                            draftStore = draftStore,
                            islandId = "caffeine_tracker",
                        ),
                    )
                }
            }
        }
        composeTestRule.waitForIdle()

        // Inline custom form starts collapsed.
        assertEquals(0, composeTestRule.onAllNodesWithTag("quick_action_custom_form_quick_chips").fetchSemanticsNodes().size)

        // Tap `+ 自定义` capsule -> expands inline on the same page.
        composeTestRule.onNodeWithTag("quick_action_custom_toggle_quick_chips").performClick()
        composeTestRule.waitForIdle()
        composeTestRule.onNodeWithTag("quick_action_custom_form_quick_chips").assertIsDisplayed()

        // Submit with empty mg -> rejected by Validate step (`mg > 0`), stays expanded, 0 records written!
        composeTestRule.onNodeWithTag("quick_action_custom_submit_quick_chips").performClick()
        composeTestRule.waitForIdle()
        assertEquals(0, savedEntries.size)
        composeTestRule.onNodeWithTag("quick_action_custom_form_quick_chips").assertIsDisplayed()

        // Enter valid mg = 80 (leaving drink blank so action defaults to '自定义饮品') -> saves & auto-collapses!
        composeTestRule.onNodeWithTag("field_input_mg").performTextInput("80")
        composeTestRule.onNodeWithTag("quick_action_custom_submit_quick_chips").performClick()
        composeTestRule.waitForIdle()

        assertEquals(1, savedEntries.size)
        assertEquals("自定义饮品", HolmFormHelpers.valueAsText(savedEntries.single().fields["drink"]))
        assertEquals(0, composeTestRule.onAllNodesWithTag("quick_action_custom_form_quick_chips").fetchSemanticsNodes().size)
    }

    // -----------------------------------------------------------------------
    // 5. A11.1 & A11.2 / E2E-2 & E2E-3: PromptStarter (0-data vs Filtered) +
    //    InlineComposer (Prefill manual protection, Offline AI Assist, 14-char auto-title)
    // -----------------------------------------------------------------------

    @Test
    fun e2e2_and_e2e3_promptStarterAndInlineComposerFullFlowAndFilteredEmptyGuard() {
        val projector = SeedProjector(loadSeedJsonObject("user_manual.json"))
        val draftStore = FormDraftStore()
        val fillProvider = buildDeterministicOfflineSmartFillProvider()
        val savedChapters = mutableListOf<StoredRecord>()

        var latestArena by mutableStateOf(projector.projectView("home"))
        var currentErrors by mutableStateOf(emptyMap<String, String>())

        composeTestRule.setContent {
            MaterialTheme {
                Box(modifier = Modifier.fillMaxWidth().requiredWidth(393.dp)) {
                    ArenaRenderer(
                        arena = latestArena,
                        serverFieldErrors = currentErrors,
                        callbacks = ArenaCallbacks(
                            onAction = { _, _ -> },
                            onFormSubmit = { binding, draft, meta ->
                                assertEquals("create_chapter", binding.action)
                                assertFalse("order_idx must never be sent from client", draft.containsKey("order_idx"))
                                val nextFields = LinkedHashMap(draft).apply {
                                    put("order_idx", FfiHolmValue.Float((savedChapters.size + 1).toDouble()))
                                }
                                savedChapters.add(StoredRecord(id = "ch_${savedChapters.size + 1}", fields = nextFields))
                                currentErrors = emptyMap()
                                draftStore.clearDraft(meta.formKey)
                                latestArena = projector.projectView(
                                    viewId = "home",
                                    recordsByEntity = mapOf("manual_chapter" to savedChapters.toList()),
                                )
                                meta.onCompleted?.invoke(true)
                            },
                            onStateChange = { _, _ -> },
                            smartFormFillProvider = fillProvider,
                            draftStore = draftStore,
                            islandId = "user_manual",
                        ),
                    )
                }
            }
        }
        composeTestRule.waitForIdle()

        // 1. At 0 chapters (`unfilteredTotalCount == 0`), PromptStarter renders 3 cards + `换一批灵感` shuffle.
        composeTestRule.onNodeWithTag("prompt_starter_container_um_empty_chapters").assertIsDisplayed()
        composeTestRule.onNodeWithTag("prompt_starter_card_sp_rhythm_morning").assertIsDisplayed()
        composeTestRule.onNodeWithTag("prompt_starter_shuffle_um_empty_chapters").performClick()
        composeTestRule.waitForIdle()
        composeTestRule.onNodeWithTag("prompt_starter_card_sp_recharge_way").assertIsDisplayed()

        // 2. Pre-write handwritten body in InlineComposer, then tap PromptStarter card -> body MUST NOT be overwritten!
        val composerKey = FormDraftKey("home", "inline_chapter_composer", null)
        composeTestRule.onNodeWithTag("inline_composer_trigger_inline_chapter_composer").performClick()
        composeTestRule.waitForIdle()
        composeTestRule.onNodeWithTag("inline_composer_body_inline_chapter_composer")
            .performTextInput("我习惯先看异步文字文档，讨论复杂方案前提前半小时发背景提纲")
        composeTestRule.waitForIdle()

        composeTestRule.onNodeWithTag("prompt_starter_card_sp_recharge_way").performClick()
        composeTestRule.waitForIdle()
        assertEquals(
            "我习惯先看异步文字文档，讨论复杂方案前提前半小时发背景提纲",
            HolmFormHelpers.valueAsText(draftStore.value(composerKey, "body")),
        )
        assertEquals(
            "真正能让我恢复能量的事",
            HolmFormHelpers.valueAsText(draftStore.value(composerKey, "title")),
        )

        // 3. Clear title & reset chapter to DEFAULT "rhythm", then tap `✨ 帮我起标题与分类` ->
        //    offline AI infers 14-char title and overwrites DEFAULT "rhythm" -> "communication" + triggers 1.2s shimmer!
        draftStore.setValue(composerKey, "title", FfiHolmValue.Text(""), FormFieldProvenance.DEFAULT)
        draftStore.setValue(composerKey, "chapter", FfiHolmValue.Text("rhythm"), FormFieldProvenance.DEFAULT)
        composeTestRule.waitForIdle()

        composeTestRule.mainClock.autoAdvance = false
        composeTestRule.onNodeWithTag("inline_composer_ai_assist_inline_chapter_composer").performClick()
        composeTestRule.mainClock.advanceTimeBy(500L)

        val inferredTitle = HolmFormHelpers.valueAsText(draftStore.value(composerKey, "title"))
        assertEquals(14, inferredTitle.codePointCount(0, inferredTitle.length))
        assertEquals("communication", HolmFormHelpers.valueAsText(draftStore.value(composerKey, "chapter")))
        // At t = 500ms (< 1200ms), 1.2s soft-green shimmer is active on newly AI-filled fields!
        composeTestRule.onNodeWithTag("field_shimmer_active_title").assertIsDisplayed()
        composeTestRule.onNodeWithTag("field_shimmer_active_chapter").assertIsDisplayed()

        // Advance past 1.2s -> shimmer auto-clears cleanly.
        composeTestRule.mainClock.advanceTimeBy(900L)
        composeTestRule.mainClock.autoAdvance = true
        composeTestRule.waitForIdle()
        assertEquals(0, composeTestRule.onAllNodesWithTag("field_shimmer_active_title").fetchSemanticsNodes().size)

        // 4. Clear title again and directly tap Submit -> client derives first 14 chars of body and saves chapter #1!
        draftStore.setValue(composerKey, "title", FfiHolmValue.Text(""), FormFieldProvenance.MANUAL)
        composeTestRule.waitForIdle()
        composeTestRule.onNodeWithTag("inline_composer_submit_inline_chapter_composer").performClick()
        composeTestRule.waitForIdle()

        assertEquals(1, savedChapters.size)
        val savedTitle = HolmFormHelpers.valueAsText(savedChapters.single().fields["title"])
        assertEquals("我习惯先看异步文字文档，讨论", savedTitle)
        assertEquals(14, savedTitle.codePointCount(0, savedTitle.length))

        val savedList = latestArena.nodes.first { it.irNodeId == "um_list_chapters" }.kind as FfiFlatNodeKind.List
        assertEquals(1, savedList.rowRecordIds.size)
        assertEquals(1u, savedList.unfilteredTotalCount)

        // 5. Filtered empty state (`audience_view = "partner"` while saved chapter has `audience = "self"`):
        //    0 matching rows while `unfilteredTotalCount == 1` -> `PromptStarter` MUST NOT show; standard EmptyState renders!
        val savedAudience = HolmFormHelpers.valueAsText(savedChapters.single().fields["audience"])
        val nonMatchingAudience = if (savedAudience == "partner") "self" else "partner"
        latestArena = projector.projectView(
            viewId = "home",
            recordsByEntity = mapOf("manual_chapter" to savedChapters.toList()),
            viewState = mapOf("audience_view" to FfiHolmValue.Text(nonMatchingAudience)),
        )
        // Simulate an unmatched sheet field_id error (`um_ch_title`) while composer is expanded:
        draftStore.setComposerExpanded(composerKey, true)
        currentErrors = mapOf("um_ch_title" to "表单校验兜底提示")
        composeTestRule.waitForIdle()

        assertEquals(
            "PromptStarter must NOT appear on filtered empty state when unfilteredTotalCount > 0",
            0,
            composeTestRule.onAllNodesWithTag("prompt_starter_container_um_empty_chapters").fetchSemanticsNodes().size,
        )
        composeTestRule.onNodeWithTag("empty_state_standard_um_empty_chapters").assertIsDisplayed()
        composeTestRule.onNodeWithTag("form_error_banner_inline_chapter_composer").assertIsDisplayed()
    }

    // -----------------------------------------------------------------------
    // 6. A11.3 / E2E-5: NaturalDraftCard (`"地铁 6 交通"` -> Edit `8` -> Discard vs Confirm)
    // -----------------------------------------------------------------------

    @Test
    fun e2e5_naturalDraftCardParsesOverwritesDefaultCategorySupportsDiscardAndConfirm() {
        val projector = SeedProjector(loadSeedJsonObject("daily_ledger.json"))
        val draftStore = FormDraftStore()
        val fillProvider = buildDeterministicOfflineSmartFillProvider()
        val savedTransactions = mutableListOf<Map<String, FfiHolmValue>>()
        var latestArena by mutableStateOf(projector.projectView("home"))

        composeTestRule.setContent {
            MaterialTheme {
                Box(modifier = Modifier.fillMaxWidth().requiredWidth(393.dp)) {
                    ArenaRenderer(
                        arena = latestArena,
                        callbacks = ArenaCallbacks(
                            onAction = { _, _ -> },
                            onFormSubmit = { binding, draft, meta ->
                                assertEquals("quick_natural_tx", binding.action)
                                savedTransactions.add(draft)
                                draftStore.clearDraft(meta.formKey)
                                meta.onCompleted?.invoke(true)
                            },
                            onStateChange = { _, _ -> },
                            smartFormFillProvider = fillProvider,
                            draftStore = draftStore,
                            islandId = "daily_ledger",
                        ),
                    )
                }
            }
        }
        composeTestRule.waitForIdle()

        // Tap sample prompt #2: `"地铁 6 交通"` -> opens editable preview card with 0 DB writes!
        composeTestRule.onNodeWithTag("natural_draft_sample_ledger_natural_draft_2").performClick()
        composeTestRule.waitForIdle()

        composeTestRule.onNodeWithTag("natural_draft_preview_ledger_natural_draft").assertIsDisplayed()
        assertEquals(0, savedTransactions.size)

        val ndKey = FormDraftKey("home", "ledger_natural_draft", null)
        // Default category "餐饮" MUST have been replaced by "交通"!
        assertEquals("交通", HolmFormHelpers.valueAsText(draftStore.value(ndKey, "category")))
        assertEquals("6", HolmFormHelpers.valueAsText(draftStore.value(ndKey, "amount")))

        // Tap `放弃` (Discard) -> closes preview with 0 DB writes!
        composeTestRule.onNodeWithTag("natural_draft_discard_ledger_natural_draft").performClick()
        composeTestRule.waitForIdle()
        assertEquals(0, composeTestRule.onAllNodesWithTag("natural_draft_preview_ledger_natural_draft").fetchSemanticsNodes().size)
        assertEquals(0, savedTransactions.size)

        // Tap `"地铁 6 交通"` again -> edit amount to `8` -> tap `确认记一笔` -> persists 1 record & collapses!
        composeTestRule.onNodeWithTag("natural_draft_sample_ledger_natural_draft_2").performClick()
        composeTestRule.waitForIdle()

        composeTestRule.onNodeWithTag("field_input_amount").performTextClearance()
        composeTestRule.onNodeWithTag("field_input_amount").performTextInput("8")
        composeTestRule.onNodeWithTag("natural_draft_confirm_ledger_natural_draft").performClick()
        composeTestRule.waitForIdle()

        assertEquals(1, savedTransactions.size)
        assertEquals(FfiHolmValue.Int(8L), savedTransactions.single()["amount"])
        assertEquals(FfiHolmValue.Text("交通"), savedTransactions.single()["category"])
        assertEquals(0, composeTestRule.onAllNodesWithTag("natural_draft_preview_ledger_natural_draft").fetchSemanticsNodes().size)
    }

    // -----------------------------------------------------------------------
    // 7. A12 / E2E-4: Sortable List Drag & `↑`/`↓` Reorder + Boundary + Rollback + Filter Hide
    // -----------------------------------------------------------------------

    @Test
    fun e2e4_sortableListSupportsButtonsDragRollbackHidesWhenFilteredAndEditPreservesOrder() {
        val projector = SeedProjector(loadSeedJsonObject("user_manual.json"))
        val records = mutableListOf(
            StoredRecord(
                id = "ch_a",
                fields = linkedMapOf(
                    "title" to FfiHolmValue.Text("第一章"),
                    "body" to FfiHolmValue.Text("内容 A"),
                    "chapter" to FfiHolmValue.Text("rhythm"),
                    "audience" to FfiHolmValue.Text("partner"),
                    "order_idx" to FfiHolmValue.Float(1.0),
                ),
            ),
            StoredRecord(
                id = "ch_b",
                fields = linkedMapOf(
                    "title" to FfiHolmValue.Text("第二章"),
                    "body" to FfiHolmValue.Text("内容 B"),
                    "chapter" to FfiHolmValue.Text("focus"),
                    "audience" to FfiHolmValue.Text("self"),
                    "order_idx" to FfiHolmValue.Float(2.0),
                ),
            ),
            StoredRecord(
                id = "ch_c",
                fields = linkedMapOf(
                    "title" to FfiHolmValue.Text("第三章"),
                    "body" to FfiHolmValue.Text("内容 C"),
                    "chapter" to FfiHolmValue.Text("recharge"),
                    "audience" to FfiHolmValue.Text("partner"),
                    "order_idx" to FfiHolmValue.Float(3.0),
                ),
            ),
        )

        var currentViewState by mutableStateOf(emptyMap<String, FfiHolmValue>())
        var latestArena by mutableStateOf(
            projector.projectView(
                viewId = "home",
                recordsByEntity = mapOf("manual_chapter" to records.toList()),
                viewState = currentViewState,
            ),
        )
        var failNextReorder = false
        val reorderCalls = mutableListOf<List<String>>()

        composeTestRule.setContent {
            MaterialTheme {
                Box(modifier = Modifier.fillMaxWidth().requiredWidth(393.dp)) {
                    ArenaRenderer(
                        arena = latestArena,
                        callbacks = ArenaCallbacks(
                            onAction = { _, _ -> },
                            onStateChange = { _, _ -> },
                            onReorderRecords = { entity, sortField, orderedIds, onRollback ->
                                assertEquals("manual_chapter", entity)
                                assertEquals("order_idx", sortField)
                                reorderCalls.add(orderedIds)
                                if (failNextReorder) {
                                    failNextReorder = false
                                    onRollback()
                                } else {
                                    orderedIds.forEachIndexed { index, recId ->
                                        val rec = records.first { it.id == recId }
                                        rec.fields["order_idx"] = FfiHolmValue.Float((index + 1).toDouble())
                                    }
                                    latestArena = projector.projectView(
                                        viewId = "home",
                                        recordsByEntity = mapOf("manual_chapter" to records.toList()),
                                        viewState = currentViewState,
                                    )
                                }
                            },
                            activeViewState = currentViewState,
                            islandId = "user_manual",
                        ),
                    )
                }
            }
        }
        composeTestRule.waitForIdle()

        // Boundary guards: first row Move Up is disabled; last row Move Down is disabled.
        composeTestRule.onNodeWithTag("list_move_up_um_list_chapters_ch_a").assertIsNotEnabled()
        composeTestRule.onNodeWithTag("list_move_down_um_list_chapters_ch_a").assertIsEnabled()
        composeTestRule.onNodeWithTag("list_move_down_um_list_chapters_ch_c").assertIsNotEnabled()
        composeTestRule.onNodeWithTag("list_move_up_um_list_chapters_ch_c").assertIsEnabled()

        // Move third chapter (`ch_c`) up via button: [ch_a, ch_b, ch_c] -> [ch_a, ch_c, ch_b]
        composeTestRule.onNodeWithTag("list_move_up_um_list_chapters_ch_c").performClick()
        composeTestRule.waitForIdle()
        assertEquals(listOf("ch_a", "ch_c", "ch_b"), reorderCalls.last())

        // Drag first chapter (`ch_a`) downward across second row via pointer gesture -> [ch_c, ch_a, ch_b]
        // (First move crosses touch slop to fire onDragStart; subsequent moves drive onDrag!)
        composeTestRule.onNodeWithTag("list_drag_handle_um_list_chapters_ch_a").performTouchInput {
            down(center)
            moveBy(Offset(0f, 24f))
            moveBy(Offset(0f, 90f))
            up()
        }
        composeTestRule.waitForIdle()
        val afterDragList = latestArena.nodes.first { it.irNodeId == "um_list_chapters" }.kind as FfiFlatNodeKind.List
        assertEquals(listOf("ch_c", "ch_a", "ch_b"), afterDragList.rowRecordIds)

        // Simulate engine reorder failure -> optimistic UI rolls back so `ch_c` remains at index 0 (Move Up disabled)!
        failNextReorder = true
        composeTestRule.onNodeWithTag("list_move_down_um_list_chapters_ch_c").performClick()
        composeTestRule.waitForIdle()
        composeTestRule.onNodeWithTag("list_move_up_um_list_chapters_ch_c").assertIsNotEnabled()

        // Edit `ch_c` (currently at rank 1.0) using real `edit_chapter` form from `user_manual.json` ->
        // `order_idx` is in `systemFields`, stripped from payload, so rank 1.0 stays intact!
        val topRecord = records.first { it.id == "ch_c" }
        val editArena = projector.projectView(
            viewId = "edit_chapter",
            editRecord = topRecord,
        )
        val editFormNode = editArena.nodes.first { it.kind is FfiFlatNodeKind.Form }
        val editForm = editFormNode.kind as FfiFlatNodeKind.Form
        assertTrue("edit form systemFields must contain order_idx", "order_idx" in editForm.systemFields)
        val editSpecs = editFormNode.childrenIndices
            .mapNotNull { editArena.nodes.getOrNull(it.toInt())?.kind as? FfiFlatNodeKind.FieldInput }
            .map { FormFieldSpec(it.field, it.fieldType, it.label, it.required, it.min, it.max, it.enumValues) }
        val (editDraft, _) = HolmFormHelpers.buildInitialFormDraftWithSources(editForm, editSpecs, NOW_MS)
        val updatedDraft = editDraft + mapOf("body" to FfiHolmValue.Text("修改正文后顺序不变"))
        val validEdit = HolmFormHelpers.validateFormDraft(updatedDraft, editForm, editSpecs, NOW_MS) as FormValidationResult.Valid
        assertFalse("Submitted edit payload must strip order_idx", validEdit.payload.containsKey("order_idx"))
        // Merge payload onto stored record (just like SQLite UPDATE): existing order_idx = 1.0 stays untouched!
        topRecord.fields.putAll(validEdit.payload)
        val afterEditArena = projector.projectView(
            viewId = "home",
            recordsByEntity = mapOf("manual_chapter" to records.toList()),
        )
        val afterEditList = afterEditArena.nodes.first { it.irNodeId == "um_list_chapters" }.kind as FfiFlatNodeKind.List
        assertEquals(listOf("ch_c", "ch_a", "ch_b"), afterEditList.rowRecordIds)

        // Filtered view (`audience_view = "partner"`) sets `reorderDisabledReason = "filtered"` -> hides all handles & arrows!
        currentViewState = mapOf("audience_view" to FfiHolmValue.Text("partner"))
        latestArena = projector.projectView(
            viewId = "home",
            recordsByEntity = mapOf("manual_chapter" to records.toList()),
            viewState = currentViewState,
        )
        composeTestRule.waitForIdle()

        assertEquals(0, composeTestRule.onAllNodesWithTag("list_drag_handle_um_list_chapters_ch_c").fetchSemanticsNodes().size)
        assertEquals(0, composeTestRule.onAllNodesWithTag("list_move_up_um_list_chapters_ch_c").fetchSemanticsNodes().size)
    }

    // -----------------------------------------------------------------------
    // 8. A10.5 & A10.8 / E2E-6: CompactForm Bottom Complete-Empty Visibility,
    //    Enum Segmented/Pills/Dropdown, Attachment Preview/Clear/Bind, Date/Time Dialog & Sheet Route
    // -----------------------------------------------------------------------

    @Test
    fun e2e6_compactFormDynamicCompleteEmptyAttachmentBindingDateMathAndSheetState() {
        // 1. Enum style Auto mapping (2-3 Segmented, 4-7 Pills, 8+ Dropdown) & Multiline check.
        assertEquals(FfiFieldInputStyle.SEGMENTED, HolmFormHelpers.resolveEffectiveEnumStyle(FfiFieldInputStyle.AUTO, 2))
        assertEquals(FfiFieldInputStyle.SEGMENTED, HolmFormHelpers.resolveEffectiveEnumStyle(FfiFieldInputStyle.AUTO, 3))
        assertEquals(FfiFieldInputStyle.PILLS, HolmFormHelpers.resolveEffectiveEnumStyle(FfiFieldInputStyle.AUTO, 4))
        assertEquals(FfiFieldInputStyle.PILLS, HolmFormHelpers.resolveEffectiveEnumStyle(FfiFieldInputStyle.AUTO, 7))
        assertEquals(FfiFieldInputStyle.DROPDOWN, HolmFormHelpers.resolveEffectiveEnumStyle(FfiFieldInputStyle.AUTO, 8))
        assertTrue(HolmFormHelpers.isMultilineTextInput(FfiFieldInputStyle.MULTILINE, FfiFieldInputRole.DEFAULT))
        assertTrue(HolmFormHelpers.isMultilineTextInput(FfiFieldInputStyle.AUTO, FfiFieldInputRole.BODY))

        // 2. Timestamp UTC-date + local-time round-trip across positive and negative UTC offsets.
        for (tzId in listOf("Asia/Shanghai", "America/Los_Angeles", "UTC")) {
            val tz = TimeZone.getTimeZone(tzId)
            val cal = Calendar.getInstance(tz).apply {
                clear()
                set(2026, Calendar.DECEMBER, 26, 19, 45, 0)
            }
            val utcMidnight = HolmFormHelpers.localTimestampToUtcMidnightMillis(cal.timeInMillis, tz)
            val recombined = HolmFormHelpers.combineUtcDateAndLocalTimeMillis(utcMidnight, 19, 45, tz)
            assertEquals("Timezone $tzId date+time round-trip mismatch", cal.timeInMillis, recombined)
        }

        // 3. PresentationMode.SHEET route state helper.
        val pushOnlyState = HolmUiState(viewStack = listOf(RouteEntry("home")))
        assertFalse(pushOnlyState.isActiveRouteSheet)
        val sheetState = HolmUiState(
            viewStack = listOf(
                RouteEntry("home"),
                RouteEntry("create_tx", presentation = FfiPresentationMode.SHEET),
            ),
        )
        assertTrue(sheetState.isActiveRouteSheet)

        // 4. FormDraftStore anti-resurrection sealing & persistence across recompositions.
        val store = FormDraftStore()
        val key = FormDraftKey("create_tx", "ledger_create_form", null)
        store.setValue(key, "title", FfiHolmValue.Text("草稿保留测试"))
        assertEquals("草稿保留测试", HolmFormHelpers.valueAsText(store.value(key, "title")))
        store.clearDraft(key)
        assertTrue(store.isSealed(key))
        // Post-submit empty write-back is ignored while sealed.
        store.setValue(key, "title", FfiHolmValue.Text(""))
        assertNull(store.value(key, "title"))
        // Real non-empty user input unseals cleanly.
        store.setValue(key, "title", FfiHolmValue.Text("新输入"))
        assertEquals("新输入", HolmFormHelpers.valueAsText(store.value(key, "title")))

        // 5. CompactForm UI verification on `daily_ledger.json` `create_tx` view + attachment preview/clear/bind.
        val app = ApplicationProvider.getApplicationContext<Application>()
        val projector = SeedProjector(loadSeedJsonObject("daily_ledger.json"))
        val createArena = projector.projectView("create_tx")
        val formDraftStore = FormDraftStore()
        val fillProvider = buildDeterministicOfflineSmartFillProvider()
        val formNode = createArena.nodes.first { it.kind is FfiFlatNodeKind.Form }
        val formKey = FormDraftKey("create_tx", formNode.irNodeId, null)

        var capturedMeta: FormSubmitMeta? = null
        val boundAttachments = mutableListOf<Triple<String, String, Int>>()

        composeTestRule.setContent {
            MaterialTheme {
                Box(modifier = Modifier.fillMaxWidth().requiredWidth(393.dp)) {
                    ArenaRenderer(
                        arena = createArena,
                        callbacks = ArenaCallbacks(
                            onAction = { _, _ -> },
                            onFormSubmit = { _, _, meta ->
                                capturedMeta = meta
                                meta.pendingAttachment?.let { img ->
                                    boundAttachments.add(Triple(meta.entity, meta.bindFieldName, img.mainJpegBytes.size))
                                }
                                formDraftStore.clearDraft(meta.formKey)
                                meta.onCompleted?.invoke(true)
                            },
                            onStateChange = { _, _ -> },
                            smartFormFillProvider = fillProvider,
                            draftStore = formDraftStore,
                            activeViewId = "create_tx",
                            islandId = "daily_ledger",
                        ),
                    )
                }
            }
        }
        composeTestRule.waitForIdle()

        // Top single-row SmartFormFillBar is displayed; bottom `补全剩余空项` is HIDDEN when untouched!
        composeTestRule.onNodeWithTag("smart_form_single_row").assertIsDisplayed()
        assertEquals(
            "Bottom complete-empty button must be hidden when form has 0 user/AI-filled fields",
            0,
            composeTestRule.onAllNodesWithTag("compact_form_complete_empty_${formNode.irNodeId}").fetchSemanticsNodes().size,
        )
        // Short enums render as Segmented (2 options: kind) and Pills (7 options: category)!
        composeTestRule.onNodeWithTag("enum_segmented_kind").assertIsDisplayed()
        composeTestRule.onNodeWithTag("enum_pills_category").assertIsDisplayed()

        // Type 1 field (`title`) -> `补全剩余空项` dynamically APPEARS at bottom-left!
        composeTestRule.onNodeWithTag("field_input_title").performTextInput("午餐小票")
        composeTestRule.waitForIdle()
        composeTestRule.onNodeWithTag("compact_form_complete_empty_${formNode.irNodeId}").assertIsDisplayed()

        // Fill all remaining blank fields (`amount` and `note`) -> `补全剩余空项` DISAPPEARS!
        composeTestRule.onNodeWithTag("field_input_amount").performTextInput("42")
        composeTestRule.onNodeWithTag("field_input_note").performTextInput("含小票照片")
        composeTestRule.waitForIdle()
        assertEquals(
            "Bottom complete-empty button must disappear when all fields are filled",
            0,
            composeTestRule.onAllNodesWithTag("compact_form_complete_empty_${formNode.irNodeId}").fetchSemanticsNodes().size,
        )

        // Attach pending image -> attachment preview strip renders; clear button removes it; re-attach & submit binds!
        val pendingImg = AgentPendingImage(
            attachmentId = null,
            mainJpegBytes = MIN_JPEG_BYTES,
            thumbJpegBytes = MIN_JPEG_BYTES,
            width = 320,
            height = 240,
            dataUrl = "data:image/jpeg;base64,AA==",
        )
        formDraftStore.setPendingAttachment(formKey, pendingImg)
        composeTestRule.waitForIdle()
        composeTestRule.onNodeWithTag("smart_form_attachment_strip").assertIsDisplayed()

        composeTestRule.onNodeWithTag("smart_form_attachment_clear").performClick()
        composeTestRule.waitForIdle()
        assertEquals(0, composeTestRule.onAllNodesWithTag("smart_form_attachment_strip").fetchSemanticsNodes().size)

        formDraftStore.setPendingAttachment(formKey, pendingImg)
        composeTestRule.waitForIdle()
        composeTestRule.onNodeWithTag("smart_form_attachment_strip").assertIsDisplayed()

        // Timestamp picker button opens Material3 DatePickerDialog and dismiss button closes it cleanly.
        composeTestRule.onNodeWithTag("timestamp_pick_spent_at").performClick()
        composeTestRule.waitForIdle()
        val cancelLabel = app.getString(R.string.action_cancel)
        composeTestRule.onNodeWithText(cancelLabel).performClick()
        composeTestRule.waitForIdle()

        // Submit form -> pending attachment forwarded in FormSubmitMeta for saveMediaAttachment + bindMediaAttachment!
        composeTestRule.onNodeWithTag("compact_form_submit_${formNode.irNodeId}").performClick()
        composeTestRule.waitForIdle()

        assertNotNull(capturedMeta?.pendingAttachment)
        assertEquals(1, boundAttachments.size)
        assertEquals("transaction", boundAttachments.single().first)
        assertEquals("title", boundAttachments.single().second)
        assertEquals(MIN_JPEG_BYTES.size, boundAttachments.single().third)
    }

    @Test
    fun v2_userManualEnglishChromeAndResolvedChapterBadgesZeroChineseLeaks() {
        assertEquals("Daily Rhythm", SeedLocalizationOverlay.localizedEnumDisplayValue("作息与精力", "user_manual", isEnglish = true))
        assertEquals("Communication", SeedLocalizationOverlay.localizedEnumDisplayValue("沟通方式", "user_manual", isEnglish = true))
        assertEquals("Deep Focus", SeedLocalizationOverlay.localizedEnumDisplayValue("专注与工作", "user_manual", isEnglish = true))
        assertEquals("Recharge", SeedLocalizationOverlay.localizedEnumDisplayValue("恢复与充电", "user_manual", isEnglish = true))
        assertEquals("All", SeedLocalizationOverlay.localizedEnumDisplayValue("全部", "user_manual", isEnglish = true))
        assertEquals("Just Me", SeedLocalizationOverlay.localizedEnumDisplayValue("给自己", "user_manual", isEnglish = true))
        assertEquals("Collaborators", SeedLocalizationOverlay.localizedEnumDisplayValue("给合作者", "user_manual", isEnglish = true))

        assertEquals("3 ch", SeedLocalizationOverlay.mapText("3 章", "user_manual", isEnglish = true))
        assertEquals("0 items", SeedLocalizationOverlay.mapText("0 条", "user_manual", isEnglish = true))
        assertEquals(
            "Energy rhythm, boundaries & recharge · Quiet by default",
            SeedLocalizationOverlay.mapText("作息节奏、沟通边界与充电方式 · 默认静音，按需打开", "user_manual", isEnglish = true),
        )
        assertEquals("Manual Chapters", SeedLocalizationOverlay.mapText("说明书章节", "user_manual", isEnglish = true))
        assertEquals("Working With Me", SeedLocalizationOverlay.mapText("与我协作与相处", "user_manual", isEnglish = true))
        assertEquals("Preference Memory Inbox", SeedLocalizationOverlay.mapText("自然偏好记忆收件箱", "user_manual", isEnglish = true))
        assertEquals("Inbox is quiet", SeedLocalizationOverlay.mapText("收件箱很安静", "user_manual", isEnglish = true))
        assertEquals("Add Preference", SeedLocalizationOverlay.mapText("添一条偏好", "user_manual", isEnglish = true))
    }
}
