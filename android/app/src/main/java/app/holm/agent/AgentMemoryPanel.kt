package app.holm.agent

/**
 * One row in the "habits used by this turn" management panel (Item 80).
 * Built from [InjectedMemoryRef] plus the local enabled/removed UI state.
 */
data class AgentMemoryPanelEntry(
    val memoryId: String,
    val category: String,
    val content: String,
    val enabled: Boolean = true,
)

/**
 * Pure reducer for the injected-memory management panel. Kept free of Compose so
 * toggle/delete state transitions are unit-testable on the JVM.
 */
object AgentMemoryPanel {
    /** Seed panel rows from the memories injected into the current turn. */
    fun fromInjected(refs: List<InjectedMemoryRef>): List<AgentMemoryPanelEntry> =
        refs.map { ref ->
            AgentMemoryPanelEntry(
                memoryId = ref.memoryId,
                category = ref.category,
                content = ref.content,
                enabled = true,
            )
        }

    fun setEnabled(
        entries: List<AgentMemoryPanelEntry>,
        memoryId: String,
        enabled: Boolean,
    ): List<AgentMemoryPanelEntry> = entries.map { entry ->
        if (entry.memoryId == memoryId) entry.copy(enabled = enabled) else entry
    }

    fun remove(
        entries: List<AgentMemoryPanelEntry>,
        memoryId: String,
    ): List<AgentMemoryPanelEntry> = entries.filterNot { it.memoryId == memoryId }

    /** Whether any row still exists (used to hide the panel body / show empty state). */
    fun isEmpty(entries: List<AgentMemoryPanelEntry>): Boolean = entries.isEmpty()
}
