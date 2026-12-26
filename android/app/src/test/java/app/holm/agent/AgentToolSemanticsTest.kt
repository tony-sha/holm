package app.holm.agent

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Table-driven coverage for Item 81 (Android processing-semantics parity):
 * every one of the 28 tools x 4 lifecycle phases x 2 locales must resolve to
 * non-blank semantic copy that never leaks the raw tool name, plus the safe
 * unknown-tool fallback, legacy alias, amount clarification special-case,
 * entity humanization, and the pure step-list reducers. Also covers the
 * Item 80 injected-memory panel reducer.
 */
class AgentToolSemanticsTest {

    private val phases = AgentToolStepPhase.values()
    private val locales = listOf(true, false) // isChinese, isEnglish

    @Test
    fun catalogContainsExactly27RustToolsAnd28WithWebSearch() {
        assertEquals(27, AgentToolSemantics.catalogToolNames.size)
        assertEquals(28, AgentToolSemantics.allToolNames.size)
        assertEquals(
            "catalog tool names must be unique",
            AgentToolSemantics.catalogToolNames.size,
            AgentToolSemantics.catalogToolNames.toSet().size,
        )
        assertTrue(AgentToolSemantics.allToolNames.contains("web_search"))
        assertTrue(AgentToolSemantics.catalogToolNames.none { it == "web_search" })
    }

    @Test
    fun everyToolEveryPhaseEveryLanguageHasNonBlankSemanticCopy() {
        var combinations = 0
        for (tool in AgentToolSemantics.allToolNames) {
            for (phase in phases) {
                for (chinese in locales) {
                    combinations++
                    val snapshot = AgentToolSemanticSnapshot(
                        toolName = tool,
                        phase = phase,
                        isChinese = chinese,
                    )
                    val copy = AgentToolSemantics.copy(snapshot)

                    assertTrue(
                        "blank main for $tool/$phase/${if (chinese) "zh" else "en"}",
                        copy.main.isNotBlank(),
                    )
                    assertTrue(
                        "blank accessibility label for $tool/$phase",
                        copy.accessibilityLabel.isNotBlank(),
                    )
                    // Default visible + spoken copy must be semantic, never the raw tool id.
                    assertFalse(
                        "raw toolName leaked into main '$tool': ${copy.main}",
                        copy.main.contains(tool),
                    )
                    assertFalse(
                        "raw toolName leaked into accessibility: ${copy.accessibilityLabel}",
                        copy.accessibilityLabel.contains(tool),
                    )

                    val step = AgentToolSemantics.toStep("id-$tool-$phase-$chinese", snapshot)
                    assertEquals(phase, step.phase)
                    assertEquals(copy.main, step.label)
                    assertEquals(copy.accessibilityLabel, step.accessibilityLabel)
                }
            }
        }
        assertEquals("28 tools x 4 phases x 2 languages", 28 * 4 * 2, combinations)
    }

    @Test
    fun unknownFutureToolUsesSafeGenericFallbackInBothLanguages() {
        val unknown = "some_future_tool_xyz"

        val zh = mapOf(
            AgentToolStepPhase.RUNNING to "正在处理…",
            AgentToolStepPhase.SUCCEEDED to "已完成",
            AgentToolStepPhase.FAILED to "这一步没有完成",
            AgentToolStepPhase.CANCELLED to "这一步已取消",
        )
        val en = mapOf(
            AgentToolStepPhase.RUNNING to "Working on it…",
            AgentToolStepPhase.SUCCEEDED to "Done",
            AgentToolStepPhase.FAILED to "That step didn't finish",
            AgentToolStepPhase.CANCELLED to "Step cancelled",
        )

        for (phase in phases) {
            val zhCopy = AgentToolSemantics.copy(
                AgentToolSemanticSnapshot(unknown, phase, isChinese = true),
            )
            val enCopy = AgentToolSemantics.copy(
                AgentToolSemanticSnapshot(unknown, phase, isChinese = false),
            )
            assertEquals(zh[phase], zhCopy.main)
            assertEquals(en[phase], enCopy.main)
            assertFalse(zhCopy.main.contains(unknown))
            assertFalse(enCopy.main.contains(unknown))
            // Unknown tool still yields a renderable step.
            val step = AgentToolSemantics.toStep("u1", AgentToolSemanticSnapshot(unknown, phase, true))
            assertEquals(phase, step.phase)
            assertTrue(step.label.isNotBlank())
        }
    }

    @Test
    fun legacyPinMiniWidgetAliasResolvesIdenticallyToCanonicalTool() {
        for (phase in phases) {
            for (chinese in locales) {
                val alias = AgentToolSemantics.copy(
                    AgentToolSemanticSnapshot("pin_mini_widget", phase, chinese),
                ).main
                val canonical = AgentToolSemantics.copy(
                    AgentToolSemanticSnapshot("prepare_pin_mini_widget", phase, chinese),
                ).main
                assertEquals(canonical, alias)
            }
        }
    }

    @Test
    fun amountErrorCodesRenderAsConfirmationQuestionNotHardFailure() {
        for (code in listOf("AMOUNT_NOT_PROVIDED_IN_USER_INPUT", "INVALID_AMOUNT")) {
            val zhStep = AgentToolSemantics.toStep(
                "amt-zh",
                AgentToolSemanticSnapshot(
                    toolName = "add_record",
                    phase = AgentToolStepPhase.FAILED,
                    isChinese = true,
                    errorCode = code,
                ),
            )
            assertEquals(AgentHumanCopy.confirmingAmountLabel(true), zhStep.label)
            assertEquals(AgentToolStepPhase.FAILED, zhStep.phase)

            val enCopy = AgentToolSemantics.copy(
                AgentToolSemanticSnapshot(
                    toolName = "add_record",
                    phase = AgentToolStepPhase.FAILED,
                    isChinese = false,
                    errorCode = code,
                ),
            )
            assertEquals(AgentHumanCopy.confirmingAmountLabel(false), enCopy.main)
        }
    }

    @Test
    fun ordinaryFailurePreservesErrorMessageForDisplay() {
        val step = AgentToolSemantics.toStep(
            "f1",
            AgentToolSemanticSnapshot(
                toolName = "query_records",
                phase = AgentToolStepPhase.FAILED,
                isChinese = true,
                errorMessage = "引擎返回了 500",
            ),
        )
        assertEquals(AgentToolStepPhase.FAILED, step.phase)
        assertEquals("引擎返回了 500", step.errorMessage)
        assertTrue(step.label.isNotBlank())
        // The raw error survives on the model (rendered in the error area / technical details).
        assertTrue(step.accessibilityLabel.contains("引擎返回了 500"))
    }

    @Test
    fun humanizeEntityUsesVocabularyAndSafeFallback() {
        assertEquals("收支流水", AgentToolSemantics.humanizeEntity("transaction", true))
        assertEquals("transactions", AgentToolSemantics.humanizeEntity("transaction", false))
        assertEquals("咖啡因记录", AgentToolSemantics.humanizeEntity("entry", true))
        assertEquals("caffeine entries", AgentToolSemantics.humanizeEntity("entry", false))

        // Unknown ids: Chinese cannot be translated safely -> null (caller omits object).
        assertNull(AgentToolSemantics.humanizeEntity("totally_unknown_entity", true))
        // English falls back to title-cased humanization.
        assertEquals("My Cool Widget", AgentToolSemantics.humanizeEntity("my_cool_widget", false))
        assertEquals("My Cool Widget", AgentToolSemantics.humanizeEntity("my-cool-widget", false))

        assertNull(AgentToolSemantics.humanizeEntity("   ", true))
    }

    @Test
    fun truncateCollapsesWhitespaceAndAppendsEllipsis() {
        assertEquals("short", AgentToolSemantics.truncate("short", 20))
        assertEquals("a b c", AgentToolSemantics.truncate("a\n b\t c", 20))
        val long = "abcdefghij"
        assertEquals("abcdef…", AgentToolSemantics.truncate(long, 6))
        assertTrue(AgentToolSemantics.truncate(long, 6).endsWith("…"))
    }

    @Test
    fun upsertToolStepAppendsThenReplacesInPlacePreservingOrder() {
        val running = AgentToolStep(
            id = "a", toolName = "list_memories", phase = AgentToolStepPhase.RUNNING,
            label = "running a", accessibilityLabel = "running a",
        )
        val done = running.copy(phase = AgentToolStepPhase.SUCCEEDED, label = "done a")

        val one = upsertToolStep(emptyList(), running)
        assertEquals(1, one.size)
        assertEquals("a", one[0].id)

        val two = upsertToolStep(one, AgentToolStep(
            id = "b", toolName = "list_todos", phase = AgentToolStepPhase.RUNNING,
            label = "running b", accessibilityLabel = "running b",
        ))
        assertEquals(listOf("a", "b"), two.map { it.id })

        val replaced = upsertToolStep(two, done)
        assertEquals(2, replaced.size)
        assertEquals(listOf("a", "b"), replaced.map { it.id })
        assertEquals(AgentToolStepPhase.SUCCEEDED, replaced[0].phase)
        assertEquals("done a", replaced[0].label)
        // Second step untouched.
        assertEquals(AgentToolStepPhase.RUNNING, replaced[1].phase)
    }

    @Test
    fun finalizeRunningToolStepsOnlyTouchesRunningAndResolvesCopy() {
        val runningA = AgentToolSemantics.toStep(
            "a", AgentToolSemanticSnapshot("list_memories", AgentToolStepPhase.RUNNING, true),
        )
        val succeededB = AgentToolSemantics.toStep(
            "b", AgentToolSemanticSnapshot("list_todos", AgentToolStepPhase.SUCCEEDED, true),
        )
        val runningC = AgentToolSemantics.toStep(
            "c", AgentToolSemanticSnapshot("query_records", AgentToolStepPhase.RUNNING, true),
        )
        val steps = listOf(runningA, succeededB, runningC)

        val failed = finalizeRunningToolSteps(
            steps,
            AgentToolStepPhase.FAILED,
            isChinese = true,
            activeIslandId = null,
            activeIslandName = null,
            errorMessage = "boom",
        )

        assertEquals(3, failed.size)
        assertEquals(AgentToolStepPhase.FAILED, failed[0].phase)
        assertEquals(AgentToolStepPhase.FAILED, failed[2].phase)
        assertEquals("boom", failed[0].errorMessage)
        assertEquals("boom", failed[2].errorMessage)
        // Terminal step is untouched (same instance semantics).
        assertEquals(succeededB, failed[1])
        assertEquals(AgentToolStepPhase.SUCCEEDED, failed[1].phase)

        // Cancellation variant.
        val cancelled = finalizeRunningToolSteps(
            steps, AgentToolStepPhase.CANCELLED, isChinese = false,
            activeIslandId = null, activeIslandName = null,
        )
        assertEquals(AgentToolStepPhase.CANCELLED, cancelled[0].phase)
        assertEquals(AgentToolStepPhase.CANCELLED, cancelled[2].phase)
        assertEquals(succeededB, cancelled[1])
    }

    @Test
    fun finalizeDoesNothingToAllTerminalSteps() {
        val done = listOf(
            AgentToolSemantics.toStep(
                "a", AgentToolSemanticSnapshot("save_memory", AgentToolStepPhase.SUCCEEDED, true),
            ),
            AgentToolSemantics.toStep(
                "b", AgentToolSemanticSnapshot("save_memory", AgentToolStepPhase.FAILED, true),
            ),
        )
        val out = finalizeRunningToolSteps(
            done, AgentToolStepPhase.CANCELLED, true, null, null,
        )
        assertEquals(done, out)
    }

    @Test
    fun terminalFlagMatchesPhase() {
        assertTrue(
            AgentToolStep(
                "x", "x", AgentToolStepPhase.SUCCEEDED, "", "",
            ).isTerminal,
        )
        assertTrue(
            AgentToolStep(
                "x", "x", AgentToolStepPhase.FAILED, "", "",
            ).isTerminal,
        )
        assertTrue(
            AgentToolStep(
                "x", "x", AgentToolStepPhase.CANCELLED, "", "",
            ).isTerminal,
        )
        assertFalse(
            AgentToolStep(
                "x", "x", AgentToolStepPhase.RUNNING, "", "",
            ).isTerminal,
        )
    }

    // --- Item 80 memory panel reducer -------------------------------------

    @Test
    fun memoryPanelReducerMapsTogglesAndRemoves() {
        val refs = listOf(
            InjectedMemoryRef(memoryId = "mem_1", category = "instruction", content = "喜欢简洁回复"),
            InjectedMemoryRef(memoryId = "mem_2", category = "habit", content = "早上喝咖啡"),
        )

        val entries = AgentMemoryPanel.fromInjected(refs)
        assertEquals(2, entries.size)
        assertTrue(entries.all { it.enabled })
        assertEquals("mem_1", entries[0].memoryId)
        assertFalse(AgentMemoryPanel.isEmpty(entries))

        val disabled = AgentMemoryPanel.setEnabled(entries, "mem_1", false)
        assertEquals(false, disabled[0].enabled)
        assertEquals(true, disabled[1].enabled)
        // Original list is immutable and untouched.
        assertTrue(entries[0].enabled)

        val removed = AgentMemoryPanel.remove(disabled, "mem_2")
        assertEquals(listOf("mem_1"), removed.map { it.memoryId })

        val empty = AgentMemoryPanel.remove(removed, "mem_1")
        assertTrue(AgentMemoryPanel.isEmpty(empty))
        assertTrue(AgentMemoryPanel.isEmpty(AgentMemoryPanel.fromInjected(emptyList())))
    }
}
