package app.holm.quickcapture

import app.holm.agent.AgentSseTransport
import app.holm.core.LlmConfig
import app.holm.network.LlmHttpClient
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.holm_ffi.FfiAuthInjection
import uniffi.holm_ffi.FfiHolmValue
import uniffi.holm_ffi.FfiHttpMethod
import uniffi.holm_ffi.FfiLlmHttpRequestSpec

class QuickCaptureModelsTest {
    @Test
    fun undoRequestUsesFourSecondDurationAndBilingualCopy() {
        assertEquals(4_000L, QuickCaptureConstants.UNDO_DURATION_MS)

        val zh = QuickCaptureUndoRequest.saved("冰美式 32 元", isChinese = true)
        assertEquals(4_000L, zh.durationMs)
        assertEquals("撤回", zh.actionLabel)
        assertTrue(zh.message.contains("冰美式"))

        val en = QuickCaptureUndoRequest.saved("Iced latte", isChinese = false)
        assertEquals(4_000L, en.durationMs)
        assertEquals("Undo", en.actionLabel)
        assertTrue(en.message.contains("Iced latte"))
    }

    @Test
    fun draftReadinessAndConfidenceThresholdsWork() {
        val ready = QuickCaptureDraft(
            entity = "entry",
            rawInput = "Iced latte 120mg",
            fields = mapOf("drink" to FfiHolmValue.Text("Iced latte"), "mg" to FfiHolmValue.Int(120L)),
            confidence = 0.9,
            missingRequired = emptyList(),
        )
        assertTrue(ready.isReadyToSave)
        assertFalse(ready.isLowConfidence)

        val missing = QuickCaptureDraft(
            entity = "entry",
            rawInput = "coffee",
            fields = mapOf("drink" to FfiHolmValue.Text("coffee")),
            confidence = 0.4,
            missingRequired = listOf("mg"),
        )
        assertFalse(missing.isReadyToSave)
        assertTrue(missing.isLowConfidence)
    }

    @Test
    fun formatValueCoversAllScalarTypes() {
        assertEquals("", QuickCaptureCopy.formatValue(FfiHolmValue.Null, isChinese = true))
        assertEquals("是", QuickCaptureCopy.formatValue(FfiHolmValue.Bool(true), isChinese = true))
        assertEquals("No", QuickCaptureCopy.formatValue(FfiHolmValue.Bool(false), isChinese = false))
        assertEquals("120", QuickCaptureCopy.formatValue(FfiHolmValue.Int(120L), isChinese = true))
        assertEquals("5.2", QuickCaptureCopy.formatValue(FfiHolmValue.Float(5.2), isChinese = true))
        assertEquals("冰美式", QuickCaptureCopy.formatValue(FfiHolmValue.Text("冰美式"), isChinese = true))
    }

    @Test
    fun bilingualCopyContainsZeroEngineeringJargon() {
        val forbidden = listOf("IR", "Schema", "SQLite", "WAL", "HLC", "UniFFI", "SHA-256")
        val samples = listOf(
            QuickCaptureCopy.placeholder(true),
            QuickCaptureCopy.placeholder(false),
            QuickCaptureCopy.saveButton(true),
            QuickCaptureCopy.saveButton(false),
            QuickCaptureCopy.lowConfidenceHint(true),
            QuickCaptureCopy.lowConfidenceHint(false),
            QuickCaptureCopy.missingHint(listOf("金额"), true),
            QuickCaptureCopy.missingHint(listOf("amount"), false),
        )
        for (text in samples) {
            for (word in forbidden) {
                assertFalse("Forbidden term '$word' leaked in '$text'", text.contains(word))
            }
        }
    }

    @Test
    fun fakeQuickCaptureEngineValidationPipelineBlocksInvalidDrafts() {
        val engine = object : QuickCaptureEngine {
            override fun parseQuickCapture(
                islandId: String,
                entity: String,
                inputText: String,
                nowMs: Long,
                tzOffsetSecs: Int,
            ) = QuickCaptureDraft(
                entity = entity,
                rawInput = inputText,
                fields = mapOf("mg" to FfiHolmValue.Int(9999L)),
                confidence = 0.5,
            )

            override fun validateQuickCaptureDraft(
                islandId: String,
                entity: String,
                draftFields: Map<String, FfiHolmValue>,
                nowMs: Long,
                tzOffsetSecs: Int,
            ): QuickCaptureValidationResult {
                val mg = (draftFields["mg"] as? FfiHolmValue.Int)?.value ?: 0L
                return if (mg > 1200L) {
                    QuickCaptureValidationResult(
                        entity = entity,
                        valid = false,
                        sanitizedFields = draftFields,
                        fieldErrors = mapOf("mg" to "数值不能超过 1200"),
                    )
                } else {
                    QuickCaptureValidationResult(
                        entity = entity,
                        valid = true,
                        sanitizedFields = draftFields,
                    )
                }
            }
        }

        val draft = engine.parseQuickCapture("caffeine", "entry", "huge coffee 9999mg", 0L, 28800)
        val validation = engine.validateQuickCaptureDraft("caffeine", "entry", draft.fields, 0L, 28800)
        assertFalse(validation.valid)
        assertTrue(validation.fieldErrors.containsKey("mg"))
    }

    @Test
    fun friendlyLabelsHideEmptyValuesDynamicPlaceholdersAndCrossIslandHint() {
        assertEquals("打卡时间", QuickCaptureCopy.friendlyFieldLabel("checked_at", true))
        assertEquals("时长(分钟)", QuickCaptureCopy.friendlyFieldLabel("duration_min", true))
        assertEquals("备注", QuickCaptureCopy.friendlyFieldLabel("note", true))
        assertFalse(QuickCaptureCopy.isDisplayableFieldValue(FfiHolmValue.Null))
        assertFalse(QuickCaptureCopy.isDisplayableFieldValue(FfiHolmValue.Text("   ")))
        assertTrue(QuickCaptureCopy.isDisplayableFieldValue(FfiHolmValue.Text("晨跑")))

        assertTrue(
            QuickCaptureCopy.placeholder("习惯与健身打卡", setOf("habit", "duration_min"), true)
                .contains("力量训练"),
        )
        assertTrue(
            QuickCaptureCopy.placeholder("极简日常记账", setOf("amount"), true)
                .contains("午餐"),
        )
        val creativePh = QuickCaptureCopy.placeholder("全能创意工作室", setOf("title", "status"), true)
        assertTrue(creativePh.contains("标题"))
        assertFalse(creativePh.contains("冰美式"))
        assertFalse(creativePh.contains("跑步"))

        // Heatmap 365-day switching regression.
        val hmCells = (0 until 365).map { idx ->
            app.holm.primitives.HeatmapCellModel("2026-$idx", 1, 1.0, 2)
        }
        assertEquals(28, app.holm.primitives.TimeRhythmLogic.filterHeatmapCells(hmCells, app.holm.primitives.HeatmapRange.DAYS_28).size)
        assertEquals(90, app.holm.primitives.TimeRhythmLogic.filterHeatmapCells(hmCells, app.holm.primitives.HeatmapRange.DAYS_90).size)
        assertEquals(365, app.holm.primitives.TimeRhythmLogic.filterHeatmapCells(hmCells, app.holm.primitives.HeatmapRange.YEAR).size)

        val alt = QuickCaptureCopy.suggestAlternativeIslandId(
            input = "火锅 100",
            currentIslandId = "habit_pulse",
            warnings = listOf("这段内容更像餐饮或消费记录"),
            islands = listOf("habit_pulse" to "习惯与健身打卡", "ledger" to "极简日常记账"),
        )
        assertEquals("ledger", alt?.first)

        // English field label map never falls back to Chinese strings.
        val bilingualDraft = QuickCaptureDraft(
            entity = "habit",
            rawInput = "Run 30 min",
            fields = mapOf("duration_min" to FfiHolmValue.Int(30L)),
            fieldLabels = mapOf("duration_min" to "时长(分钟)"),
            fieldLabelsEn = mapOf("duration_min" to "Duration (min)"),
            confidence = 0.9,
        )
        assertEquals("Duration (min)", bilingualDraft.fieldLabelsEn["duration_min"])
        assertEquals("时长(分钟)", bilingualDraft.fieldLabels["duration_min"])
    }

    @Test
    fun llmConfigIsConfiguredRequiresKeyForCloudProviders() {
        val unconfiguredCloud = app.holm.core.LlmConfig(
            providerId = "openai",
            baseUrl = "https://api.openai.com/v1",
            modelId = "gpt-4o-mini",
            apiKey = "",
            requiresApiKey = true,
        )
        assertFalse(unconfiguredCloud.isConfigured)

        val configuredCloud = unconfiguredCloud.copy(apiKey = "sk-test")
        assertTrue(configuredCloud.isConfigured)

        val configuredLocal = app.holm.core.LlmConfig(
            providerId = "ollama",
            baseUrl = "http://127.0.0.1:11434/v1",
            modelId = "qwen2.5:7b",
            apiKey = "",
            requiresApiKey = false,
        )
        assertTrue(configuredLocal.isConfigured)
    }

    @Test
    fun localGatewayPlaceholderBearerInjectsOnlyForKeylessLocalGatewayAndNeverLeaksElsewhere() {
        val client = LlmHttpClient()

        // 1. Keyless local gateway preset injects "Bearer local" across LlmHttpClient and AgentSseTransport
        val gatewayDefault = LlmConfig(
            providerId = "local_gateway",
            baseUrl = "http://127.0.0.1:3425/v1",
            modelId = "auto/deepseek-v4.1-flash-1214",
            protocolFamily = "OpenAiCompatible",
            apiKey = "",
            requiresApiKey = false,
        )
        assertEquals("local", LlmHttpClient.resolveEffectiveApiKey(gatewayDefault))
        assertEquals("local", AgentSseTransport.resolveEffectiveApiKey(gatewayDefault))

        val gatewaySpec = FfiLlmHttpRequestSpec(
            method = FfiHttpMethod.GET,
            url = "http://127.0.0.1:3425/v1/models",
            headers = emptyList(),
            authInjection = FfiAuthInjection.BEARER_AUTHORIZATION,
            bodyJson = null,
            timeoutSecs = 15u,
        )
        val gatewayRequest = client.buildOkHttpRequest(
            gatewaySpec,
            LlmHttpClient.resolveEffectiveApiKey(gatewayDefault),
        ).build()
        assertEquals("Bearer local", gatewayRequest.header("Authorization"))

        // 2. Emulator loopback alias (10.0.2.2) custom port with providerId="local_gateway", and custom_gateway on :3425
        val emulatorGateway = gatewayDefault.copy(baseUrl = "http://10.0.2.2:4321/v1")
        assertEquals("local", LlmHttpClient.resolveEffectiveApiKey(emulatorGateway))
        val port3425Gateway = gatewayDefault.copy(providerId = "custom_gateway", baseUrl = "http://localhost:3425/v1")
        assertEquals("local", LlmHttpClient.resolveEffectiveApiKey(port3425Gateway))

        // 3. Explicit non-empty token is preserved verbatim
        val explicitKeyGateway = gatewayDefault.copy(apiKey = "user-custom-token")
        assertEquals("user-custom-token", LlmHttpClient.resolveEffectiveApiKey(explicitKeyGateway))

        // 4. Other local engines (Ollama / LM Studio / MLX) never receive "local"
        for (otherLocal in listOf(
            LlmConfig(providerId = "ollama", baseUrl = "http://127.0.0.1:11434/v1", modelId = "qwen3:8b", apiKey = "", requiresApiKey = false),
            LlmConfig(providerId = "lm_studio", baseUrl = "http://127.0.0.1:1234/v1", modelId = "qwen2.5-7b", apiKey = "", requiresApiKey = false),
            LlmConfig(providerId = "mlx", baseUrl = "http://127.0.0.1:8080/v1", modelId = "gemma-3-4b", apiKey = "", requiresApiKey = false),
        )) {
            val resolved = LlmHttpClient.resolveEffectiveApiKey(otherLocal)
            assertEquals("", resolved)
            assertEquals("", AgentSseTransport.resolveEffectiveApiKey(otherLocal))
            val req = client.buildOkHttpRequest(
                gatewaySpec.copy(authInjection = FfiAuthInjection.NONE),
                resolved,
            ).build()
            assertNull(req.header("Authorization"))
        }

        // 5. External/cloud endpoints NEVER receive "local", even if providerId="local_gateway" and requiresApiKey=false
        for (externalCfg in listOf(
            LlmConfig(providerId = "openai", baseUrl = "https://api.openai.com/v1", modelId = "gpt-4.1-mini", apiKey = "", requiresApiKey = true),
            LlmConfig(providerId = "openai", baseUrl = "https://api.openai.com/v1", modelId = "gpt-4.1-mini", apiKey = "", requiresApiKey = false),
            LlmConfig(providerId = "local_gateway", baseUrl = "https://remote.example.com/v1", modelId = "auto/model", apiKey = "", requiresApiKey = false),
            LlmConfig(providerId = "local_gateway", baseUrl = "http://192.168.1.25:3425/v1", modelId = "auto/model", apiKey = "", requiresApiKey = false),
        )) {
            assertEquals("", LlmHttpClient.resolveEffectiveApiKey(externalCfg))
            assertEquals("", AgentSseTransport.resolveEffectiveApiKey(externalCfg))
            val req = client.buildOkHttpRequest(gatewaySpec, LlmHttpClient.resolveEffectiveApiKey(externalCfg)).build()
            assertNull(req.header("Authorization"))
        }

        // 6. requiresApiKey=true or non-OpenAI protocol never injects "local"
        assertEquals("", LlmHttpClient.resolveEffectiveApiKey(gatewayDefault.copy(requiresApiKey = true)))
        assertEquals("", LlmHttpClient.resolveEffectiveApiKey(gatewayDefault.copy(protocolFamily = "AnthropicMessages")))
    }
}
