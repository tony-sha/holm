package app.holm.primitives

import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiFormMode
import uniffi.holm_ffi.FfiFormPresentation
import uniffi.holm_ffi.FfiHolmValue
import uniffi.holm_ffi.FfiResolvedArena

/**
 * Pure deterministic helpers for Item 99 capture pack rules:
 * - `A10.4`: Home primary form resolution (prevents `InlineComposer`, `NaturalDraft`, or
 *   `ActionChips.custom_form` from hijacking `QuickCaptureBar` or `MarkdownSyncSheet`).
 * - `A11.2`: Strict 0-data `PromptStarter` visibility (`unfilteredTotalCount == 0u`, never on filtered empty).
 * - `A12`: `sortable` list eligibility & bounded index reordering.
 */
object PrimaryFormResolver {
    fun customFormIndices(arena: FfiResolvedArena): Set<Int> {
        val out = LinkedHashSet<Int>()
        for (node in arena.nodes) {
            val chips = node.kind as? FfiFlatNodeKind.ActionChips ?: continue
            chips.customFormNodeIndex?.let { out.add(it.toInt()) }
        }
        return out
    }

    /**
     * Resolves the best submit `Form` on [arena] for `QuickCaptureBar` targeting [targetEntityId]:
     * 1. Non-`custom_form` `COMPACT` `CREATE` form for [targetEntityId]
     * 2. Non-`custom_form` `NATURAL_DRAFT` or `INLINE_COMPOSER` `CREATE` form for [targetEntityId]
     * 3. `ActionChips.custom_form` `CREATE` form for [targetEntityId]
     * 4. Any form matching [targetEntityId]
     */
    fun resolveQuickCaptureForm(
        arena: FfiResolvedArena,
        targetEntityId: String,
    ): FfiFlatNodeKind.Form? {
        val customIndices = customFormIndices(arena)
        val candidates = arena.nodes.mapIndexedNotNull { idx, node ->
            val form = node.kind as? FfiFlatNodeKind.Form ?: return@mapIndexedNotNull null
            if (form.entity == targetEntityId) Triple(idx, idx in customIndices, form) else null
        }
        if (candidates.isEmpty()) return null

        candidates.firstOrNull { (_, isCustom, f) ->
            !isCustom && f.mode == FfiFormMode.CREATE && f.presentation == FfiFormPresentation.COMPACT
        }?.let { return it.third }

        candidates.firstOrNull { (_, isCustom, f) ->
            !isCustom && f.mode == FfiFormMode.CREATE
        }?.let { return it.third }

        candidates.firstOrNull { (_, _, f) ->
            f.mode == FfiFormMode.CREATE
        }?.let { return it.third }

        return candidates.first().third
    }

    /**
     * Resolves the target entity for `MarkdownSyncSheet` without letting home-page secondary inline
     * capture cards (such as `object_afterlife`'s `care_natural_draft` for `care_log` or
     * `ActionChips.custom_form`) override the island's primary entity.
     */
    fun resolveMarkdownSyncEntity(
        arena: FfiResolvedArena?,
        primarySchemaEntityId: String?,
    ): String {
        if (arena != null) {
            val customIndices = customFormIndices(arena)
            val forms = arena.nodes.mapIndexedNotNull { idx, node ->
                val form = node.kind as? FfiFlatNodeKind.Form ?: return@mapIndexedNotNull null
                (idx in customIndices) to form
            }
            // Prefer an explicit full COMPACT form on the current view when it matches primary entity or no primary entity is known.
            forms.firstOrNull { (isCustom, f) ->
                !isCustom &&
                    f.presentation == FfiFormPresentation.COMPACT &&
                    (primarySchemaEntityId == null || f.entity == primarySchemaEntityId)
            }?.let { return it.second.entity }

            if (!primarySchemaEntityId.isNullOrBlank()) {
                return primarySchemaEntityId
            }

            forms.firstOrNull { (isCustom, f) ->
                !isCustom && f.presentation == FfiFormPresentation.COMPACT
            }?.let { return it.second.entity }

            forms.firstOrNull { (isCustom, _) -> !isCustom }?.let { return it.second.entity }
            forms.firstOrNull()?.let { return it.second.entity }
        }
        return primarySchemaEntityId?.takeIf { it.isNotBlank() } ?: "entries"
    }
}

object HolmListReorderHelper {
    /**
     * `PromptStarter` cards are shown ONLY when `starterPrompts` is non-empty AND
     * the parent list's `unfilteredTotalCount == 0u` (true 0-data cold start, never filtered-empty!).
     */
    fun shouldShowPromptStarter(
        emptyKind: FfiFlatNodeKind.EmptyState,
        parentUnfilteredTotalCount: UInt?,
    ): Boolean = emptyKind.starterPrompts.isNotEmpty() && (parentUnfilteredTotalCount ?: 0u) == 0u

    fun hasActiveSearchInArenaOrState(
        nodes: List<uniffi.holm_ffi.FfiFlatResolvedNode>,
        viewState: Map<String, FfiHolmValue>,
        islandId: String?,
    ): Boolean {
        if (nodes.any { n -> (n.kind as? FfiFlatNodeKind.SearchBar)?.currentValue?.isNotBlank() == true }) {
            return true
        }
        for ((key, value) in viewState) {
            val text = (value as? FfiHolmValue.Text)?.value?.trim().orEmpty()
            if (text.isEmpty()) continue
            val lowerKey = key.lowercase()
            if (lowerKey.contains("search") || lowerKey.contains("query") || lowerKey == "q") {
                return true
            }
            if (islandId == "user_manual" &&
                (lowerKey == "manual_audience" || lowerKey == "audience_view" || lowerKey == "chapter_filter") &&
                !text.equals("all", ignoreCase = true)
            ) {
                return true
            }
        }
        return false
    }

    /**
     * `sortable` list drag handles and `↑`/`↓` buttons are enabled ONLY when:
     * - `sortable == true`
     * - `reorderDisabledReason == null` (no active server filter state)
     * - `!isEmpty` and `rowRecordIds.size == childCount` and `childCount > 0`
     * - `sortEntity` and `sortField` are present
     * - No active client cross-filter or search query is active.
     */
    fun isReorderEnabled(
        listKind: FfiFlatNodeKind.List,
        childCount: Int,
        hasActiveCrossFilter: Boolean,
        hasActiveSearch: Boolean,
    ): Boolean {
        if (!listKind.sortable) return false
        if (listKind.reorderDisabledReason != null) return false
        if (listKind.isEmpty || childCount <= 0) return false
        if (listKind.rowRecordIds.size != childCount) return false
        if (listKind.sortEntity.isNullOrBlank() || listKind.sortField.isNullOrBlank()) return false
        if (hasActiveCrossFilter || hasActiveSearch) return false
        return true
    }

    /**
     * Pure bounded move from [fromIndex] to [toIndex]. Out-of-bounds or no-op indices return [ids] unchanged.
     */
    fun moveItem(ids: List<String>, fromIndex: Int, toIndex: Int): List<String> {
        if (ids.size <= 1) return ids
        if (fromIndex !in ids.indices || toIndex !in ids.indices || fromIndex == toIndex) return ids
        val mutable = ids.toMutableList()
        val moved = mutable.removeAt(fromIndex)
        mutable.add(toIndex, moved)
        return mutable
    }
}
