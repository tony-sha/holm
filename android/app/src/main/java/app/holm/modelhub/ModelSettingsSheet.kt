package app.holm.modelhub

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import app.holm.R
import app.holm.core.LlmConfig
import app.holm.network.LlmCallResult
import app.holm.network.LlmHttpClient
import kotlinx.coroutines.launch
import uniffi.holm_ffi.FfiKeySniffMatch
import uniffi.holm_ffi.FfiProtocolFamily
import uniffi.holm_ffi.hubListPresets
import uniffi.holm_ffi.hubNormalizeBaseUrl
import uniffi.holm_ffi.hubSniffApiKey

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ModelSettingsSheet(
    currentConfig: LlmConfig,
    llmClient: LlmHttpClient,
    onSave: (LlmConfig) -> Unit,
    onDismiss: () -> Unit,
) {
    val presets = remember { hubListPresets() }
    val scope = rememberCoroutineScope()

    var providerId by remember(currentConfig) { mutableStateOf(currentConfig.providerId) }
    var baseUrl by remember(currentConfig) { mutableStateOf(currentConfig.baseUrl) }
    var modelId by remember(currentConfig) { mutableStateOf(currentConfig.modelId) }
    var apiKey by remember(currentConfig) { mutableStateOf(currentConfig.apiKey) }
    var protocolFamily by remember(currentConfig) { mutableStateOf(currentConfig.protocolFamily) }
    var requiresKey by remember(currentConfig) { mutableStateOf(currentConfig.requiresApiKey) }
    var statusMessage by remember { mutableStateOf<String?>(null) }
    var testing by remember { mutableStateOf(false) }

    val testOk = stringResource(R.string.model_test_ok)
    val savedMsg = stringResource(R.string.model_save_success)

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(stringResource(R.string.model_title), style = MaterialTheme.typography.titleLarge)
            Text(
                stringResource(R.string.model_local_notice),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )

            Text(stringResource(R.string.model_provider_label), style = MaterialTheme.typography.labelLarge)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                presets.forEach { preset ->
                    FilterChip(
                        selected = providerId == preset.providerId,
                        onClick = {
                            providerId = preset.providerId
                            baseUrl = preset.defaultBaseUrl
                            modelId = preset.defaultModelId
                            requiresKey = preset.requiresApiKey
                            protocolFamily = when (preset.protocolFamily) {
                                FfiProtocolFamily.ANTHROPIC_MESSAGES -> "AnthropicMessages"
                                FfiProtocolFamily.GEMINI_GENERATE_CONTENT -> "GeminiGenerateContent"
                                FfiProtocolFamily.OPEN_AI_COMPATIBLE -> "OpenAiCompatible"
                            }
                        },
                        label = { Text(preset.displayName) },
                    )
                }
                // Quick-fill MLX local server preset (even before Integrator adds it to Rust presets)
                FilterChip(
                    selected = providerId == "mlx",
                    onClick = {
                        providerId = "mlx"
                        baseUrl = "http://127.0.0.1:8080/v1"
                        modelId = "mlx-community/Qwen2.5-7B-Instruct-4bit"
                        protocolFamily = "OpenAiCompatible"
                        requiresKey = false
                    },
                    label = { Text("MLX (Local)") },
                )
            }

            OutlinedTextField(
                value = baseUrl,
                onValueChange = { baseUrl = it },
                label = { Text(stringResource(R.string.model_base_url_label)) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )

            OutlinedTextField(
                value = modelId,
                onValueChange = { modelId = it },
                label = { Text(stringResource(R.string.model_id_label)) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )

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
                    modifier = Modifier.weight(1f),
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
                            ),
                        )
                        statusMessage = savedMsg
                    },
                    modifier = Modifier.weight(1f),
                ) {
                    Text(stringResource(R.string.action_save))
                }
            }
        }
    }
}
