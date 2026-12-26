package app.holm.modelhub

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import app.holm.R
import app.holm.agent.dismissKeyboardOnOutsideTap
import app.holm.agent.rememberDismissKeyboardOnScrollConnection
import app.holm.core.LlmConfig
import app.holm.core.WebSearchConfig
import app.holm.network.DiscoveredModelOption
import app.holm.network.FetchModelsResult
import app.holm.network.LlmCallResult
import app.holm.network.LlmHttpClient
import app.holm.network.ModelReasoningCapability
import app.holm.network.ReasoningCapabilitySupport
import app.holm.network.ReasoningParameterStyle
import app.holm.theme.LocalHolmTheme
import kotlinx.coroutines.launch
import uniffi.holm_ffi.FfiKeySniffMatch
import uniffi.holm_ffi.FfiProtocolFamily
import uniffi.holm_ffi.hubListPresets
import uniffi.holm_ffi.hubNormalizeBaseUrl
import uniffi.holm_ffi.hubSniffApiKey
import java.util.Locale

/**
 * Compact reasoning level capsule rendered beside TalkBar / Shaper controls (Design v2 §3.3).
 * Strictly visible ONLY in State 1 (ExplicitLevels) and State 2 (BooleanToggle);
 * completely hidden in State 3 (UnsupportedOrOmitted / null).
 */
@Composable
fun ReasoningEffortPill(
    capability: ModelReasoningCapability?,
    currentEffort: String?,
    onSelectEffort: (String?) -> Unit,
    isChinese: Boolean,
    modifier: Modifier = Modifier,
) {
    if (capability == null || capability.support == ReasoningCapabilitySupport.UNSUPPORTED_OR_OMITTED) {
        return
    }
    val theme = LocalHolmTheme.current
    var menuOpen by remember { mutableStateOf(false) }

    val label = when {
        currentEffort.isNullOrBlank() -> if (isChinese) "思考：默认 ▾" else "Thinking: Auto ▾"
        capability.support == ReasoningCapabilitySupport.BOOLEAN_TOGGLE -> when (currentEffort) {
            ModelReasoningCapability.SENTINEL_ON -> if (isChinese) "思考：开 ▾" else "Thinking: On ▾"
            ModelReasoningCapability.SENTINEL_OFF -> if (isChinese) "思考：关 ▾" else "Thinking: Off ▾"
            else -> "${ModelReasoningCapability.displayLabelForLevel(currentEffort, isChinese)} ▾"
        }
        else -> "${ModelReasoningCapability.displayLabelForLevel(currentEffort, isChinese)} ▾"
    }

    Box(modifier = modifier) {
        Surface(
            shape = RoundedCornerShape(999.dp),
            color = if (currentEffort.isNullOrBlank()) theme.bgCard else theme.accent.copy(alpha = 0.12f),
            border = BorderStroke(
                1.dp,
                if (currentEffort.isNullOrBlank()) theme.border else theme.accent.copy(alpha = 0.40f),
            ),
            modifier = Modifier
                .clip(RoundedCornerShape(999.dp))
                .clickable { menuOpen = true },
        ) {
            Text(
                text = label,
                style = MaterialTheme.typography.labelSmall,
                color = if (currentEffort.isNullOrBlank()) theme.textSecondary else theme.accent,
                fontWeight = FontWeight.Medium,
                modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
            )
        }
        DropdownMenu(
            expanded = menuOpen,
            onDismissRequest = { menuOpen = false },
        ) {
            DropdownMenuItem(
                text = { Text(if (isChinese) "默认（跟随厂商）" else "Default (Provider)") },
                onClick = {
                    menuOpen = false
                    onSelectEffort(null)
                },
            )
            when (capability.support) {
                ReasoningCapabilitySupport.EXPLICIT_LEVELS -> {
                    capability.availableLevels.forEach { level ->
                        DropdownMenuItem(
                            text = { Text(ModelReasoningCapability.displayLabelForLevel(level, isChinese)) },
                            onClick = {
                                menuOpen = false
                                onSelectEffort(level)
                            },
                        )
                    }
                }
                ReasoningCapabilitySupport.BOOLEAN_TOGGLE -> {
                    DropdownMenuItem(
                        text = { Text(if (isChinese) "开启思考" else "Thinking On") },
                        onClick = {
                            menuOpen = false
                            onSelectEffort(ModelReasoningCapability.SENTINEL_ON)
                        },
                    )
                    DropdownMenuItem(
                        text = { Text(if (isChinese) "关闭思考" else "Thinking Off") },
                        onClick = {
                            menuOpen = false
                            onSelectEffort(ModelReasoningCapability.SENTINEL_OFF)
                        },
                    )
                }
                ReasoningCapabilitySupport.UNSUPPORTED_OR_OMITTED -> Unit
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ModelSettingsSheet(
    currentConfig: LlmConfig,
    llmClient: LlmHttpClient,
    onSave: (LlmConfig) -> Unit,
    onDismiss: () -> Unit,
    currentWebSearchConfig: WebSearchConfig = WebSearchConfig(),
    onSaveWebSearchConfig: (WebSearchConfig) -> Unit = {},
    initialReasoningCapability: ModelReasoningCapability? = null,
    onModelsDiscovered: ((providerId: String, baseUrl: String, models: List<DiscoveredModelOption>) -> Unit)? = null,
) {
    val presets = remember { hubListPresets() }
    val scope = rememberCoroutineScope()
    val theme = LocalHolmTheme.current
    val isChinese = remember { Locale.getDefault().language.startsWith("zh") }
    val focusManager = LocalFocusManager.current
    val keyboardController = LocalSoftwareKeyboardController.current
    val scrollDismissConnection = rememberDismissKeyboardOnScrollConnection(focusManager, keyboardController)

    var providerId by remember(currentConfig) { mutableStateOf(currentConfig.providerId) }
    var baseUrl by remember(currentConfig) { mutableStateOf(currentConfig.baseUrl) }
    var modelId by remember(currentConfig) { mutableStateOf(currentConfig.modelId) }
    var apiKey by remember(currentConfig) { mutableStateOf(currentConfig.apiKey) }
    var protocolFamily by remember(currentConfig) { mutableStateOf(currentConfig.protocolFamily) }
    var requiresKey by remember(currentConfig) { mutableStateOf(currentConfig.requiresApiKey) }
    var reasoningEffort by remember(currentConfig) { mutableStateOf(currentConfig.reasoningEffort) }
    var reasoningStyle by remember(currentConfig) { mutableStateOf(currentConfig.reasoningStyle) }
    var manualOverride by remember(currentConfig) { mutableStateOf(currentConfig.manualReasoningEffortOverride.orEmpty()) }
    var showAdvancedReasoning by remember { mutableStateOf(false) }

    var discoveredModels by remember { mutableStateOf<List<DiscoveredModelOption>>(emptyList()) }
    var modelSearchQuery by remember { mutableStateOf("") }
    var refreshingModels by remember { mutableStateOf(false) }
    var activeCapability by remember(currentConfig, initialReasoningCapability) {
        mutableStateOf(initialReasoningCapability)
    }

    var statusMessage by remember { mutableStateOf<String?>(null) }
    var testing by remember { mutableStateOf(false) }

    var webSearchEnabled by remember(currentWebSearchConfig) { mutableStateOf(currentWebSearchConfig.enabled) }
    var webSearchProvider by remember(currentWebSearchConfig) { mutableStateOf(currentWebSearchConfig.provider) }
    var webSearchApiKey by remember(currentWebSearchConfig) { mutableStateOf(currentWebSearchConfig.customApiKey) }
    var preferNativeSearch by remember(currentWebSearchConfig) { mutableStateOf(currentWebSearchConfig.preferNativeModelSearch) }

    val testOk = stringResource(R.string.model_test_ok)
    val savedMsg = stringResource(R.string.model_save_success)

    fun applyModelSwitch(nextModelId: String, nextCap: ModelReasoningCapability?) {
        modelId = nextModelId
        activeCapability = nextCap
        // Auto-reset reasoning effort & manual override on model switch if incompatible (Design v2 §3.4.1).
        manualOverride = ""
        if (nextCap == null || !nextCap.isSelectionValid(reasoningEffort)) {
            reasoningEffort = null
            reasoningStyle = nextCap?.parameterStyle?.wireName
        } else {
            reasoningStyle = nextCap.parameterStyle.wireName
        }
    }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .nestedScroll(scrollDismissConnection)
                .dismissKeyboardOnOutsideTap(focusManager, keyboardController)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = stringResource(R.string.model_title),
                style = MaterialTheme.typography.titleLarge,
                modifier = Modifier.semantics { heading() },
            )
            Text(
                stringResource(R.string.model_local_notice),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )

            Text(stringResource(R.string.model_provider_label), style = MaterialTheme.typography.labelLarge)
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                presets.forEach { preset ->
                    val selected = providerId == preset.providerId
                    FilterChip(
                        selected = selected,
                        onClick = {
                            providerId = preset.providerId
                            baseUrl = preset.defaultBaseUrl
                            requiresKey = preset.requiresApiKey
                            protocolFamily = when (preset.protocolFamily) {
                                FfiProtocolFamily.ANTHROPIC_MESSAGES -> "AnthropicMessages"
                                FfiProtocolFamily.GEMINI_GENERATE_CONTENT -> "GeminiGenerateContent"
                                FfiProtocolFamily.OPEN_AI_COMPATIBLE -> "OpenAiCompatible"
                            }
                            discoveredModels = emptyList()
                            applyModelSwitch(preset.defaultModelId, null)
                        },
                        modifier = Modifier
                            .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                            .semantics {
                                contentDescription = preset.displayName
                                stateDescription = if (selected) {
                                    if (isChinese) "已选中" else "Selected"
                                } else {
                                    if (isChinese) "未选中" else "Not selected"
                                }
                            },
                        label = { Text(preset.displayName) },
                    )
                }
            }

            OutlinedTextField(
                value = baseUrl,
                onValueChange = { baseUrl = it },
                label = { Text(stringResource(R.string.model_base_url_label)) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                OutlinedTextField(
                    value = modelId,
                    onValueChange = { typed ->
                        val matched = discoveredModels.firstOrNull { it.modelId == typed.trim() }
                        applyModelSwitch(typed, matched?.reasoningCapability)
                    },
                    label = { Text(stringResource(R.string.model_id_label)) },
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                )
                OutlinedButton(
                    enabled = !refreshingModels,
                    onClick = {
                        refreshingModels = true
                        statusMessage = null
                        val normalized = runCatching { hubNormalizeBaseUrl(baseUrl) }.getOrDefault(baseUrl.trim())
                        val cfg = LlmConfig(
                            providerId = providerId,
                            baseUrl = normalized,
                            modelId = modelId.trim(),
                            protocolFamily = protocolFamily,
                            apiKey = apiKey.trim(),
                            requiresApiKey = requiresKey,
                        )
                        scope.launch {
                            when (val res = llmClient.fetchModels(cfg)) {
                                is FetchModelsResult.Failure -> {
                                    statusMessage = "${res.error.title}: ${res.error.actionableHint}"
                                }
                                is FetchModelsResult.Success -> {
                                    val isOllama = providerId.equals("ollama", ignoreCase = true) ||
                                        normalized.contains(":11434")
                                    val enriched = if (isOllama) {
                                        val selectedId = modelId.trim().ifBlank { res.models.firstOrNull()?.modelId.orEmpty() }
                                        val ollamaCap = if (selectedId.isNotEmpty()) {
                                            llmClient.fetchOllamaShowCapability(normalized, selectedId)
                                        } else {
                                            null
                                        }
                                        res.models.map { opt ->
                                            if (opt.modelId == selectedId && ollamaCap != null) {
                                                opt.copy(reasoningCapability = ollamaCap)
                                            } else {
                                                opt
                                            }
                                        }
                                    } else {
                                        res.models
                                    }
                                    discoveredModels = enriched
                                    onModelsDiscovered?.invoke(providerId, normalized, enriched)
                                    val matched = enriched.firstOrNull { it.modelId == modelId.trim() }
                                    activeCapability = matched?.reasoningCapability
                                    if (activeCapability == null || activeCapability?.isSelectionValid(reasoningEffort) != true) {
                                        reasoningEffort = null
                                        reasoningStyle = activeCapability?.parameterStyle?.wireName
                                    } else {
                                        reasoningStyle = activeCapability?.parameterStyle?.wireName
                                    }
                                    statusMessage = if (isChinese) {
                                        "已拉取 ${enriched.size} 个可用模型"
                                    } else {
                                        "Loaded ${enriched.size} available models"
                                    }
                                }
                            }
                            refreshingModels = false
                        }
                    },
                    modifier = Modifier.sizeIn(minHeight = 48.dp),
                ) {
                    if (refreshingModels) {
                        CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp)
                    } else {
                        Text(stringResource(R.string.model_refresh_list))
                    }
                }
            }

            if (discoveredModels.isNotEmpty()) {
                if (discoveredModels.size > 6) {
                    OutlinedTextField(
                        value = modelSearchQuery,
                        onValueChange = { modelSearchQuery = it },
                        placeholder = { Text(stringResource(R.string.model_search_hint)) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                val filteredModels = remember(discoveredModels, modelSearchQuery) {
                    val q = modelSearchQuery.trim()
                    if (q.isEmpty()) discoveredModels.take(12)
                    else discoveredModels.filter {
                        it.modelId.contains(q, ignoreCase = true) ||
                            it.displayName.contains(q, ignoreCase = true)
                    }.take(12)
                }
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    filteredModels.forEach { opt ->
                        val selected = modelId.trim() == opt.modelId
                        FilterChip(
                            selected = selected,
                            onClick = {
                                applyModelSwitch(opt.modelId, opt.reasoningCapability)
                                val isOllama = providerId.equals("ollama", ignoreCase = true) ||
                                    baseUrl.contains(":11434")
                                if (isOllama && opt.reasoningCapability == null) {
                                    val normalized = runCatching { hubNormalizeBaseUrl(baseUrl) }.getOrDefault(baseUrl.trim())
                                    scope.launch {
                                        val cap = llmClient.fetchOllamaShowCapability(normalized, opt.modelId)
                                        if (modelId.trim() == opt.modelId) {
                                            activeCapability = cap
                                            reasoningStyle = cap?.parameterStyle?.wireName
                                        }
                                    }
                                }
                            },
                            label = { Text(opt.displayName) },
                        )
                    }
                }
            }

            // --- Pillar B: 100% Provider-Dynamic 3-State Reasoning Selector (ZERO hardcoded model tables) ---
            Surface(
                shape = RoundedCornerShape(14.dp),
                color = theme.bgCard,
                border = BorderStroke(1.dp, theme.border),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(
                    modifier = Modifier.padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        text = stringResource(R.string.reasoning_section_title),
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        color = theme.textPrimary,
                    )
                    val cap = activeCapability
                    when (cap?.support) {
                        ReasoningCapabilitySupport.EXPLICIT_LEVELS -> {
                            FlowRow(
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                FilterChip(
                                    selected = reasoningEffort.isNullOrBlank(),
                                    onClick = {
                                        reasoningEffort = null
                                        reasoningStyle = cap.parameterStyle.wireName
                                    },
                                    label = { Text(stringResource(R.string.reasoning_default_provider)) },
                                )
                                cap.availableLevels.forEach { wireLevel ->
                                    FilterChip(
                                        selected = reasoningEffort == wireLevel,
                                        onClick = {
                                            reasoningEffort = wireLevel
                                            reasoningStyle = cap.parameterStyle.wireName
                                        },
                                        label = {
                                            Text(ModelReasoningCapability.displayLabelForLevel(wireLevel, isChinese))
                                        },
                                    )
                                }
                            }
                        }

                        ReasoningCapabilitySupport.BOOLEAN_TOGGLE -> {
                            FlowRow(
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                FilterChip(
                                    selected = reasoningEffort.isNullOrBlank(),
                                    onClick = {
                                        reasoningEffort = null
                                        reasoningStyle = cap.parameterStyle.wireName
                                    },
                                    label = { Text(stringResource(R.string.reasoning_default_provider)) },
                                )
                                FilterChip(
                                    selected = reasoningEffort == ModelReasoningCapability.SENTINEL_ON,
                                    onClick = {
                                        reasoningEffort = ModelReasoningCapability.SENTINEL_ON
                                        reasoningStyle = cap.parameterStyle.wireName
                                    },
                                    label = { Text(stringResource(R.string.reasoning_toggle_on)) },
                                )
                                FilterChip(
                                    selected = reasoningEffort == ModelReasoningCapability.SENTINEL_OFF,
                                    onClick = {
                                        reasoningEffort = ModelReasoningCapability.SENTINEL_OFF
                                        reasoningStyle = cap.parameterStyle.wireName
                                    },
                                    label = { Text(stringResource(R.string.reasoning_toggle_off)) },
                                )
                            }
                            if (cap.parameterStyle == ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT) {
                                Text(
                                    text = stringResource(R.string.reasoning_provider_param_note),
                                    style = MaterialTheme.typography.labelSmall,
                                    color = theme.textSecondary,
                                )
                            }
                        }

                        else -> {
                            // State 3: Honest zero-guesswork notice + collapsed optional free-text advanced override.
                            Text(
                                text = stringResource(R.string.reasoning_state3_honest_note),
                                style = MaterialTheme.typography.bodySmall,
                                color = theme.textSecondary,
                            )
                            TextButton(onClick = { showAdvancedReasoning = !showAdvancedReasoning }) {
                                Text(
                                    if (showAdvancedReasoning) {
                                        stringResource(R.string.reasoning_hide_advanced)
                                    } else {
                                        stringResource(R.string.reasoning_show_advanced)
                                    },
                                )
                            }
                            if (showAdvancedReasoning) {
                                OutlinedTextField(
                                    value = manualOverride,
                                    onValueChange = { manualOverride = it },
                                    label = { Text(stringResource(R.string.reasoning_manual_override_label)) },
                                    singleLine = true,
                                    modifier = Modifier.fillMaxWidth(),
                                )
                            }
                        }
                    }
                }
            }

            OutlinedTextField(
                value = apiKey,
                onValueChange = { raw ->
                    apiKey = raw
                    val sniff = hubSniffApiKey(raw)
                    val match = sniff.matchKind
                    if (match is FfiKeySniffMatch.Exact) {
                        presets.firstOrNull { it.providerId == match.providerId }?.let { preset ->
                            providerId = preset.providerId
                            baseUrl = preset.defaultBaseUrl
                            if (modelId.isBlank()) modelId = preset.defaultModelId
                            requiresKey = preset.requiresApiKey
                        }
                    }
                },
                label = { Text(stringResource(R.string.model_api_key_label)) },
                supportingText = { Text(stringResource(R.string.model_api_key_hint)) },
                visualTransformation = PasswordVisualTransformation(),
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )

            HorizontalDivider(color = theme.border)

            // --- On-Device Privacy-First Web Search Section (Design v2 §5.2) ---
            Surface(
                shape = RoundedCornerShape(14.dp),
                color = theme.bgCard,
                border = BorderStroke(1.dp, theme.border),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(
                    modifier = Modifier.padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .sizeIn(minHeight = 48.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = stringResource(R.string.web_search_title),
                                style = MaterialTheme.typography.titleSmall,
                                fontWeight = FontWeight.SemiBold,
                                color = theme.textPrimary,
                            )
                            Text(
                                text = stringResource(R.string.web_search_privacy_note),
                                style = MaterialTheme.typography.labelSmall,
                                color = theme.textSecondary,
                            )
                        }
                        Switch(
                            checked = webSearchEnabled,
                            onCheckedChange = { checked ->
                                webSearchEnabled = checked
                                onSaveWebSearchConfig(
                                    WebSearchConfig(
                                        enabled = checked,
                                        provider = webSearchProvider,
                                        customApiKey = webSearchApiKey.trim(),
                                        preferNativeModelSearch = preferNativeSearch,
                                    ),
                                )
                            },
                            modifier = Modifier
                                .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                                .semantics {
                                    contentDescription = if (isChinese) "开关联网搜索" else "Toggle web search"
                                    stateDescription = if (webSearchEnabled) {
                                        if (isChinese) "已开启" else "Enabled"
                                    } else {
                                        if (isChinese) "已关闭" else "Disabled"
                                    }
                                },
                        )
                    }

                    if (webSearchEnabled) {
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            val providerChoices = listOf(
                                "public" to if (isChinese) "免 Key 公开搜索" else "Public (No Key)",
                                "tavily" to "Tavily",
                                "brave" to "Brave",
                            )
                            providerChoices.forEach { (id, label) ->
                                val selected = webSearchProvider == id
                                FilterChip(
                                    selected = selected,
                                    onClick = { webSearchProvider = id },
                                    modifier = Modifier
                                        .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                                        .semantics {
                                            contentDescription = if (isChinese) "搜索来源：$label" else "Search provider: $label"
                                            stateDescription = if (selected) {
                                                if (isChinese) "已选中" else "Selected"
                                            } else {
                                                if (isChinese) "未选中" else "Not selected"
                                            }
                                        },
                                    label = { Text(label) },
                                )
                            }
                        }

                        if (webSearchProvider != "public") {
                            OutlinedTextField(
                                value = webSearchApiKey,
                                onValueChange = { webSearchApiKey = it },
                                label = {
                                    Text(
                                        if (isChinese) {
                                            "${webSearchProvider.replaceFirstChar { it.uppercase() }} API Key（可选）"
                                        } else {
                                            "${webSearchProvider.replaceFirstChar { it.uppercase() }} API Key (optional)"
                                        },
                                    )
                                },
                                supportingText = {
                                    Text(
                                        if (isChinese) "加密存于本机密钥库；留空时自动回退免 Key 公开搜索"
                                        else "Stored encrypted locally; falls back to public search if empty",
                                    )
                                },
                                visualTransformation = PasswordVisualTransformation(),
                                singleLine = true,
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }

                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .sizeIn(minHeight = 48.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(
                                text = if (isChinese) "优先模型自带搜索" else "Prefer model native search",
                                style = MaterialTheme.typography.bodySmall,
                                color = theme.textSecondary,
                                modifier = Modifier.weight(1f),
                            )
                            Switch(
                                checked = preferNativeSearch,
                                onCheckedChange = { preferNativeSearch = it },
                                modifier = Modifier
                                    .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                                    .semantics {
                                        contentDescription = if (isChinese) "优先模型自带搜索" else "Prefer model native search"
                                        stateDescription = if (preferNativeSearch) {
                                            if (isChinese) "已开启" else "Enabled"
                                        } else {
                                            if (isChinese) "已关闭" else "Disabled"
                                        }
                                    },
                            )
                        }
                    }
                }
            }

            if (!statusMessage.isNullOrBlank()) {
                Text(statusMessage.orEmpty(), style = MaterialTheme.typography.bodyMedium)
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                OutlinedButton(
                    onClick = {
                        testing = true
                        statusMessage = null
                        val normalized = runCatching { hubNormalizeBaseUrl(baseUrl) }.getOrDefault(baseUrl.trim())
                        val cfg = LlmConfig(
                            providerId = providerId,
                            baseUrl = normalized,
                            modelId = modelId.trim(),
                            protocolFamily = protocolFamily,
                            apiKey = apiKey.trim(),
                            requiresApiKey = requiresKey,
                        )
                        scope.launch {
                            when (val res = llmClient.probe(cfg)) {
                                is LlmCallResult.Success -> statusMessage = testOk
                                is LlmCallResult.Failure -> statusMessage = "${res.error.title}: ${res.error.actionableHint}"
                            }
                            testing = false
                        }
                    },
                    enabled = !testing,
                    modifier = Modifier
                        .weight(1f)
                        .sizeIn(minHeight = 48.dp),
                ) {
                    Text(stringResource(R.string.model_test_connection))
                }
                Button(
                    onClick = {
                        val normalized = runCatching { hubNormalizeBaseUrl(baseUrl) }.getOrDefault(baseUrl.trim())
                        onSave(
                            LlmConfig(
                                providerId = providerId,
                                baseUrl = normalized,
                                modelId = modelId.trim(),
                                protocolFamily = protocolFamily,
                                apiKey = apiKey.trim(),
                                requiresApiKey = requiresKey,
                                reasoningEffort = reasoningEffort?.trim()?.takeIf { it.isNotEmpty() },
                                reasoningStyle = reasoningStyle?.trim()?.takeIf { it.isNotEmpty() },
                                manualReasoningEffortOverride = manualOverride.trim().takeIf { it.isNotEmpty() },
                            ),
                        )
                        onSaveWebSearchConfig(
                            WebSearchConfig(
                                enabled = webSearchEnabled,
                                provider = webSearchProvider,
                                customApiKey = webSearchApiKey.trim(),
                                preferNativeModelSearch = preferNativeSearch,
                            ),
                        )
                        statusMessage = savedMsg
                    },
                    modifier = Modifier
                        .weight(1f)
                        .sizeIn(minHeight = 48.dp),
                ) {
                    Text(stringResource(R.string.action_save))
                }
            }
        }
    }
}
