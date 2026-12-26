package app.holm.ui

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import uniffi.holm_ffi.FfiActionBinding
import uniffi.holm_ffi.FfiHolmValue

/**
 * One arena action that is waiting for an explicit declarative confirmation.
 *
 * Item113 E-DELETE-01: the decision-journal "delete this choice" button carries a
 * `confirm` spec. Android previously executed the binding straight from the renderer,
 * bypassing the spec entirely (an immediate, unrecoverable delete with no dialog).
 * The staged request keeps the exact binding (including the resolved `record_id`
 * params) and form draft so confirming dispatches the same action the user tapped.
 */
data class PendingArenaAction(
    val binding: FfiActionBinding,
    val formDraft: Map<String, FfiHolmValue>,
    val savedToastFallback: String,
)

/**
 * Pure routing gate for declarative `confirm` specs on arena actions.
 *
 * The class has no Android/FFI-engine dependency beyond the generated plain data
 * classes, so the stage / cancel / confirm lifecycle is unit-testable on the JVM.
 *
 * Semantics, matching the Apple `IslandStore` staging path:
 *  - [request] with a non-null `confirm` spec stages the action and returns `true`;
 *    the caller MUST NOT execute it yet.
 *  - [request] without a confirm spec returns `false` and the caller executes immediately.
 *  - [confirm] atomically takes and clears the staged request. A second confirm (double
 *    tap / re-entrant callback) returns `null`, so the action runs at most once.
 *  - [cancel] / dialog dismiss drops the staged request without executing anything,
 *    preserving the record.
 */
class ArenaActionConfirmGate {
    private val _pending = MutableStateFlow<PendingArenaAction?>(null)
    val pending: StateFlow<PendingArenaAction?> = _pending.asStateFlow()

    fun request(
        binding: FfiActionBinding,
        formDraft: Map<String, FfiHolmValue>,
        savedToastFallback: String,
    ): Boolean {
        if (binding.confirm == null) return false
        _pending.value = PendingArenaAction(binding, formDraft, savedToastFallback)
        return true
    }

    fun confirm(): PendingArenaAction? {
        val current = _pending.value ?: return null
        _pending.value = null
        return current
    }

    fun cancel() {
        _pending.value = null
    }
}

/**
 * Pure selection of the feedback message after an arena action runs.
 *
 * The runtime toast (e.g. "已删除记录" for `delete_decision`) always wins. The
 * `savedToastFallback` is only used for insertions that did not carry an explicit toast.
 * Extracted from `HolmViewModel.executeAction` so the confirm→feedback mapping is
 * directly unit-testable.
 */
object ArenaActionToastPolicy {
    fun resolve(
        runtimeToast: String?,
        mutated: Boolean,
        insertedRecordCount: Int,
        savedToastFallback: String,
    ): String? = runtimeToast
        ?: if (mutated && insertedRecordCount > 0) savedToastFallback else null
}
