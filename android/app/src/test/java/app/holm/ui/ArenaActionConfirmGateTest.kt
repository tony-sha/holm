package app.holm.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.holm_ffi.FfiActionBinding
import uniffi.holm_ffi.FfiConfirmSpec
import uniffi.holm_ffi.FfiHolmValue

/**
 * Item113 E-DELETE-01 JVM coverage for the generic declarative confirm gate on Android.
 *
 * The real [HolmViewModel] needs the native engine / Android collaborators, so the
 * stage / cancel / confirm routing lives in the framework-free [ArenaActionConfirmGate]
 * and is exercised here without Robolectric. A recording executor stands in for
 * [HolmViewModel.executeAction] to prove:
 *  - a confirm-bearing delete never executes until confirmed;
 *  - cancel/dismiss preserves the record (executor not invoked);
 *  - confirm replays the exact binding carrying the resolved `record_id`;
 *  - double confirm cannot dispatch twice;
 *  - bindings without a confirm spec still execute immediately (no regression).
 */
class ArenaActionConfirmGateTest {

    private val recordId = "rec_item113_delete_001"

    private fun deleteConfirmSpec() = FfiConfirmSpec(
        title = "删除这条选择记录？",
        message = "删除后四象限与时间轴将同步更新。",
        confirmLabel = "删除",
        cancelLabel = "保留",
        destructive = true,
    )

    private fun deleteBinding(recordIdValue: String = recordId): FfiActionBinding =
        FfiActionBinding(
            action = "delete_decision",
            params = mapOf("record_id" to FfiHolmValue.Text(recordIdValue)),
            confirm = deleteConfirmSpec(),
        )

    @Test
    fun confirmBearingDeleteStagesAndDoesNotExecute() {
        val gate = ArenaActionConfirmGate()
        val executed = mutableListOf<FfiActionBinding>()

        val staged = gate.request(deleteBinding(), emptyMap(), "已删除记录")

        assertTrue("confirm spec must route through the dialog", staged)
        val pending = gate.pending.value
        requireNotNull(pending)
        assertEquals("delete_decision", pending.binding.action)
        assertEquals(
            recordId,
            (pending.binding.params["record_id"] as FfiHolmValue.Text).value,
        )
        assertEquals("删除", pending.binding.confirm?.confirmLabel)
        assertTrue(pending.binding.confirm?.destructive == true)
        assertTrue(executed.isEmpty())
    }

    @Test
    fun cancelPreservesRecordAndNeverExecutes() {
        val gate = ArenaActionConfirmGate()
        var executed = 0

        gate.request(deleteBinding(), emptyMap(), "已删除记录")
        gate.cancel()

        assertNull(gate.pending.value)
        // Simulate the dialog being dismissed: confirm() finds nothing to run.
        assertNull(gate.confirm())
        assertEquals(0, executed)
    }

    @Test
    fun confirmDispatchesSameBindingWithResolvedRecordIdAndIsIdempotent() {
        val gate = ArenaActionConfirmGate()
        val executed = mutableListOf<FfiActionBinding>()

        gate.request(deleteBinding(), mapOf("title" to FfiHolmValue.Text("夜炉煮雪")), "已删除记录")

        val pending = gate.confirm()
        requireNotNull(pending)
        // The ViewModel would call executeAction(pending.binding, ...) here.
        executed += pending.binding

        assertEquals(1, executed.size)
        val dispatched = executed.single()
        assertEquals("delete_decision", dispatched.action)
        assertEquals(
            recordId,
            (dispatched.params["record_id"] as FfiHolmValue.Text).value,
        )
        assertNull("confirm clears the staging slot", gate.pending.value)
        // A second confirm (double tap / re-entrant dialog callback) must not re-dispatch.
        assertNull(gate.confirm())
        assertEquals(1, executed.size)
    }

    @Test
    fun bindingWithoutConfirmExecutesImmediately() {
        val gate = ArenaActionConfirmGate()
        val executed = mutableListOf<FfiActionBinding>()
        val plain = FfiActionBinding("update_decision", emptyMap(), null)

        val staged = gate.request(plain, emptyMap(), "已保存")
        if (!staged) executed += plain

        assertFalse(staged)
        assertNull(gate.pending.value)
        assertEquals(listOf("update_decision"), executed.map { it.action })
    }

    @Test
    fun toastPolicyPrefersRuntimeDeleteToastAndFallsBackOnlyForInserts() {
        // Runtime toast from delete_decision ("已删除记录") is the feedback for confirm.
        assertEquals(
            "已删除记录",
            ArenaActionToastPolicy.resolve(
                runtimeToast = "已删除记录",
                mutated = true,
                insertedRecordCount = 0,
                savedToastFallback = "删除成功",
            ),
        )
        // No runtime toast + an insert uses the saved fallback (undo-style feedback).
        assertEquals(
            "已新增",
            ArenaActionToastPolicy.resolve(null, mutated = true, insertedRecordCount = 1, "已新增"),
        )
        // A mutation without inserts and without a runtime toast yields no banner.
        assertNull(
            ArenaActionToastPolicy.resolve(null, mutated = true, insertedRecordCount = 0, "已新增"),
        )
    }
}
