package app.holm.primitives

import app.holm.ui.HolmSensoryCue
import app.holm.ui.HolmSensoryEngine
import app.holm.ui.HolmSensorySynthesizer
import app.holm.ui.SensoryPreferencesStore
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.abs
import kotlin.math.roundToInt

private class InMemorySensoryPrefs : SensoryPreferencesStore {
    private val map = HashMap<String, Boolean>()
    override fun getBoolean(key: String, defaultValue: Boolean): Boolean = map[key] ?: defaultValue
    override fun putBoolean(key: String, value: Boolean) {
        map[key] = value
    }
}

class TactileSensoryTest {
    @Test
    fun sensoryEngineDefaultsSoundOffAndSupportsToggle() {
        val prefs = InMemorySensoryPrefs()
        val engine = HolmSensoryEngine(prefs)
        assertFalse("TC-V050-36: micro-sound must default strictly OFF", engine.isSoundEnabled)
        assertTrue(engine.isHapticsEnabled)

        assertTrue(engine.toggleSound())
        assertTrue(engine.isSoundEnabled)

        val reloaded = HolmSensoryEngine(prefs)
        assertTrue(reloaded.isSoundEnabled)

        reloaded.setSoundEnabled(false)
        assertFalse(reloaded.isSoundEnabled)
    }

    @Test
    fun synthesizerGeneratesBoundedWaveformsWithCleanTails() {
        for (cue in HolmSensoryCue.entries) {
            val samples = HolmSensorySynthesizer.synthesizeSamples(cue)
            val expected = (cue.durationSeconds * HolmSensorySynthesizer.DEFAULT_SAMPLE_RATE).roundToInt()
            assertEquals("Duration mismatch for $cue", expected, samples.size)
            assertTrue(samples.isNotEmpty())
            assertTrue("Tail should fade to silence for $cue", abs(samples.last().toInt()) <= 4)
        }
    }

    @Test
    fun tactileDialMathQuantizesClampsAndEliminatesFloatTails() {
        assertEquals(0.3, TactileDialMath.quantize(0.1 + 0.2, 0.0, 10.0, 0.1), 0.0)
        assertEquals("4.3", TactileDialMath.format(4.300000000000001, 0.0, 10.0, 0.1))
        assertEquals(0.0, TactileDialMath.quantize(-12.0, 0.0, 10.0, 0.5), 0.0)
        assertEquals(10.0, TactileDialMath.quantize(42.0, 0.0, 10.0, 0.5), 0.0)
        assertEquals(2.0, TactileDialMath.quantize(Double.NaN, 2.0, 8.0, 0.5), 0.0)
        assertEquals("0", TactileDialMath.format(-0.0, -5.0, 5.0, 1.0))

        var v = 0.0
        repeat(86) {
            v = TactileDialMath.stepValue(v, 1, 0.0, 10.0, 0.05)
        }
        assertEquals(4.3, v, 0.0)
        assertEquals("4.30", TactileDialMath.format(v, 0.0, 10.0, 0.05))
        assertEquals(10.0, TactileDialMath.stepValue(9.5, 5, 0.0, 10.0, 0.5), 0.0)
        assertEquals(0.0, TactileDialMath.stepValue(0.5, -5, 0.0, 10.0, 0.5), 0.0)
        assertEquals(0.5f, TactileDialMath.fraction(5.0, 0.0, 10.0), 1e-6f)
    }

    @Test
    fun tactileDialModelHumanizesBareFieldFallback() {
        val model = TactileDialModel(
            field = "daily_cups",
            label = "   ",
            value = 99.0,
            min = 0.0,
            max = 12.0,
            step = 1.0,
            unit = "杯",
        )
        assertEquals(12.0, model.quantizedValue, 0.0)
        assertEquals("Daily Cups", model.resolvedLabel)
    }

    @Test
    fun tactileDialStepLabelIsNotClampedToMin() {
        // Visual-P1-1 regression: min=2700, max=6500, step=100, unit="K" must show "100", never "2700".
        assertEquals("100", TactileDialMath.formatPlain(100.0))
        assertEquals("0.5", TactileDialMath.formatPlain(0.5))
        assertTrue(TactileDialMath.formatPlain(100.0) != "2700")
    }

    @Test
    fun celebrationConstantsMatchDesignSpec() {
        assertTrue(HolmCelebrationConstants.MAX_CONFETTI_PIECES <= 28)
        assertEquals(1_200, HolmCelebrationConstants.CONFETTI_DURATION_MS)
        assertEquals(450L, HolmCelebrationConstants.STAMP_HOLD_CHARGE_MS)
    }

    @Test
    fun allInteractivePrimitivesAreIsolatedFromAncestorLongPress() {
        // A7: every tactile primitive must own its gestures; long-press AI focus is header-only.
        for (kind in HolmInteractiveGestureIsolation.InteractivePrimitiveKind.entries) {
            assertTrue(
                "Primitive $kind must be isolated from ancestor long-press focus",
                HolmInteractiveGestureIsolation.isolatesAncestorLongPress(kind),
            )
        }
        assertEquals(
            HolmInteractiveGestureIsolation.AiModifyTarget.HEADER_ONLY,
            HolmInteractiveGestureIsolation.aiModifyTarget(hasInteractiveChild = true),
        )
        assertEquals(
            HolmInteractiveGestureIsolation.AiModifyTarget.CONTAINER,
            HolmInteractiveGestureIsolation.aiModifyTarget(hasInteractiveChild = false),
        )
    }

    @Test
    fun stampHoldCancelsOnlyBeyondTouchSlop() {
        val slop = 24f
        assertFalse(HolmInteractiveGestureIsolation.shouldCancelStampHold(dxPx = 0f, dyPx = 0f, touchSlopPx = slop))
        assertFalse(HolmInteractiveGestureIsolation.shouldCancelStampHold(dxPx = 10f, dyPx = 10f, touchSlopPx = slop))
        assertFalse(HolmInteractiveGestureIsolation.shouldCancelStampHold(dxPx = 24f, dyPx = 0f, touchSlopPx = slop))
        assertTrue(HolmInteractiveGestureIsolation.shouldCancelStampHold(dxPx = 0f, dyPx = 25f, touchSlopPx = slop))
        assertTrue(HolmInteractiveGestureIsolation.shouldCancelStampHold(dxPx = -20f, dyPx = 30f, touchSlopPx = slop))
    }
}
