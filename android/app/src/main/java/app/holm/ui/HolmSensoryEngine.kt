package app.holm.ui

import android.content.Context
import android.content.SharedPreferences
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioTrack
import android.view.HapticFeedbackConstants
import android.view.View
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin

/**
 * Discrete tactile and optional synthesized micro-audio cues used across Holm v0.5.0.
 */
enum class HolmSensoryCue(val durationSeconds: Double) {
    /** Crisp 12ms mechanical detent tick when crossing a dial step. */
    TICK(0.012),

    /** Warm 65ms damped thump when stamping a habit tile. */
    STAMP(0.065),

    /** Airy 35ms card flip snap for blind-box reveals. */
    FLIP(0.035),

    /** Soft dual-tone bell chime (C5 + E5) on goal/timer completion. */
    CHIME(0.180),

    /** Subtle 18ms muted double bump when a dial clamps at min/max. */
    BOUNDARY(0.018),
}

/**
 * Pure-Kotlin, zero-asset PCM waveform synthesizer for Holm's optional micro-sound feedback.
 *
 * Generates short enveloped 16-bit mono PCM waveforms strictly in memory — **0** audio resource
 * files bundled in the APK.
 */
object HolmSensorySynthesizer {
    const val DEFAULT_SAMPLE_RATE: Int = 22_050

    fun synthesizeSamples(
        cue: HolmSensoryCue,
        sampleRate: Int = DEFAULT_SAMPLE_RATE,
    ): ShortArray {
        val safeRate = sampleRate.coerceAtLeast(8_000)
        val frameCount = (cue.durationSeconds * safeRate).roundToInt().coerceAtLeast(1)
        val samples = ShortArray(frameCount)
        val twoPi = 2.0 * PI
        var phase = 0.0
        val denom = (frameCount - 1).coerceAtLeast(1).toDouble()

        for (i in 0 until frameCount) {
            val progress = i.toDouble() / denom
            val t = i.toDouble() / safeRate.toDouble()
            val value: Double = when (cue) {
                HolmSensoryCue.TICK -> {
                    val freq = 1_800.0 - 950.0 * progress
                    phase += twoPi * freq / safeRate
                    val env = exp(-progress * 8.5) * min(1.0, progress / 0.08)
                    sin(phase) * env * 0.28
                }

                HolmSensoryCue.STAMP -> {
                    val freq = 165.0 - 109.0 * progress.pow(0.55)
                    phase += twoPi * freq / safeRate
                    val bodyEnv = exp(-progress * 5.2) * min(1.0, progress / 0.04)
                    val click = sin(twoPi * 920.0 * t) * exp(-progress * 28.0) * 0.16
                    (sin(phase) * bodyEnv * 0.42) + click
                }

                HolmSensoryCue.FLIP -> {
                    val freq = 520.0 + 680.0 * progress
                    phase += twoPi * freq / safeRate
                    val env = sin(progress * PI) * exp(-progress * 2.2)
                    val ripple = sin(twoPi * 2_400.0 * t + sin(twoPi * 310.0 * t)) * 0.25
                    (sin(phase) * 0.75 + ripple) * env * 0.22
                }

                HolmSensoryCue.CHIME -> {
                    val env1 = exp(-progress * 4.4) * min(1.0, progress / 0.025)
                    val e5Progress = ((progress - 0.18) / 0.82).coerceAtLeast(0.0)
                    val env2 = if (progress >= 0.18) {
                        exp(-e5Progress * 4.0) * min(1.0, e5Progress / 0.03)
                    } else {
                        0.0
                    }
                    val tone1 = sin(twoPi * 523.25 * t) * env1
                    val tone2 = sin(twoPi * 659.25 * t) * env2
                    (tone1 * 0.24) + (tone2 * 0.20)
                }

                HolmSensoryCue.BOUNDARY -> {
                    val freq = 240.0 - 90.0 * progress
                    phase += twoPi * freq / safeRate
                    val bump1 = exp(-((progress - 0.2) * 14.0).pow(2.0))
                    val bump2 = exp(-((progress - 0.7) * 14.0).pow(2.0)) * 0.65
                    sin(phase) * (bump1 + bump2) * 0.25
                }
            }

            val tailFade = if (progress > 0.92) ((1.0 - progress) / 0.08).coerceAtLeast(0.0) else 1.0
            val clamped = (value * tailFade).coerceIn(-1.0, 1.0)
            val safe = if (clamped.isFinite()) clamped else 0.0
            samples[i] = (safe * Short.MAX_VALUE).roundToInt().coerceIn(
                Short.MIN_VALUE.toInt(),
                Short.MAX_VALUE.toInt(),
            ).toShort()
        }
        return samples
    }
}

/**
 * Simple preference store abstraction so unit tests can run on the JVM without Android mocks.
 */
interface SensoryPreferencesStore {
    fun getBoolean(key: String, defaultValue: Boolean): Boolean
    fun putBoolean(key: String, value: Boolean)
}

private class AndroidSensoryPreferencesStore(
    private val prefs: SharedPreferences,
) : SensoryPreferencesStore {
    override fun getBoolean(key: String, defaultValue: Boolean): Boolean =
        prefs.getBoolean(key, defaultValue)

    override fun putBoolean(key: String, value: Boolean) {
        prefs.edit().putBoolean(key, value).apply()
    }
}

/**
 * Unified tactile haptic + optional synthesized micro-sound engine for Holm v0.5.0.
 *
 * Key invariants (TC-V050-36):
 * - **Micro-sound strictly defaults to `false` (off)** and supports one-tap toggle.
 * - **Zero bundled audio files**; waveforms are synthesized on demand in pure Kotlin.
 * - Respects system ringer mode (silent/vibrate) and silently degrades to haptics on error.
 */
class HolmSensoryEngine(
    private val preferences: SensoryPreferencesStore,
    private val context: Context? = null,
) {
    companion object {
        const val PREFS_NAME = "holm_sensory_prefs"
        const val KEY_SOUND_ENABLED = "holm.sensory.sound_enabled"
        const val KEY_HAPTICS_ENABLED = "holm.sensory.haptics_enabled"

        fun fromContext(context: Context): HolmSensoryEngine {
            val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            return HolmSensoryEngine(AndroidSensoryPreferencesStore(prefs), context.applicationContext)
        }
    }

    var isSoundEnabled: Boolean = preferences.getBoolean(KEY_SOUND_ENABLED, false)
        private set

    var isHapticsEnabled: Boolean = preferences.getBoolean(KEY_HAPTICS_ENABLED, true)
        private set

    private var audioUnavailable = false
    private val cachedWaveforms = HashMap<HolmSensoryCue, ShortArray>()

    fun setSoundEnabled(enabled: Boolean) {
        isSoundEnabled = enabled
        preferences.putBoolean(KEY_SOUND_ENABLED, enabled)
    }

    fun toggleSound(): Boolean {
        setSoundEnabled(!isSoundEnabled)
        return isSoundEnabled
    }

    fun setHapticsEnabled(enabled: Boolean) {
        isHapticsEnabled = enabled
        preferences.putBoolean(KEY_HAPTICS_ENABLED, enabled)
    }

    fun play(cue: HolmSensoryCue, view: View? = null) {
        if (isHapticsEnabled && view != null) {
            triggerHaptic(cue, view)
        }
        if (isSoundEnabled && !audioUnavailable && context != null) {
            playSynthesizedSound(cue, context)
        }
    }

    private fun triggerHaptic(cue: HolmSensoryCue, view: View) {
        try {
            val constant = when (cue) {
                HolmSensoryCue.TICK -> HapticFeedbackConstants.CLOCK_TICK
                HolmSensoryCue.STAMP -> HapticFeedbackConstants.CONTEXT_CLICK
                HolmSensoryCue.FLIP -> HapticFeedbackConstants.VIRTUAL_KEY
                HolmSensoryCue.CHIME -> HapticFeedbackConstants.CONFIRM
                HolmSensoryCue.BOUNDARY -> HapticFeedbackConstants.LONG_PRESS
            }
            view.performHapticFeedback(constant)
        } catch (_: Throwable) {
            // Silently ignore on headless/unsupported devices.
        }
    }

    private fun playSynthesizedSound(cue: HolmSensoryCue, ctx: Context) {
        try {
            val audioManager = ctx.getSystemService(Context.AUDIO_SERVICE) as? AudioManager
            if (audioManager != null && audioManager.ringerMode != AudioManager.RINGER_MODE_NORMAL) {
                return
            }
            val pcm = cachedWaveforms.getOrPut(cue) {
                HolmSensorySynthesizer.synthesizeSamples(cue)
            }
            val byteSize = pcm.size * 2
            val track = AudioTrack.Builder()
                .setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_ASSISTANCE_SONIFICATION)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                        .build(),
                )
                .setAudioFormat(
                    AudioFormat.Builder()
                        .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                        .setSampleRate(HolmSensorySynthesizer.DEFAULT_SAMPLE_RATE)
                        .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
                        .build(),
                )
                .setBufferSizeInBytes(byteSize)
                .setTransferMode(AudioTrack.MODE_STATIC)
                .build()
            track.write(pcm, 0, pcm.size)
            track.setNotificationMarkerPosition(pcm.size)
            track.setPlaybackPositionUpdateListener(
                object : AudioTrack.OnPlaybackPositionUpdateListener {
                    override fun onMarkerReached(t: AudioTrack?) {
                        try {
                            t?.release()
                        } catch (_: Throwable) {
                        }
                    }

                    override fun onPeriodicNotification(t: AudioTrack?) = Unit
                },
            )
            track.play()
        } catch (_: Throwable) {
            // Degrade silently to pure haptics if AudioTrack cannot initialize.
            audioUnavailable = true
        }
    }

    @Suppress("unused")
    fun peakAmplitude(cue: HolmSensoryCue): Int {
        val samples = cachedWaveforms.getOrPut(cue) {
            HolmSensorySynthesizer.synthesizeSamples(cue)
        }
        var max = 0
        for (s in samples) {
            val a = abs(s.toInt())
            if (a > max) max = a
        }
        return max
    }
}

@Composable
fun rememberHolmSensoryEngine(): HolmSensoryEngine {
    val context = LocalContext.current
    return remember(context) { HolmSensoryEngine.fromContext(context) }
}

@Composable
fun rememberPlaySensoryCue(): (HolmSensoryCue) -> Unit {
    val engine = rememberHolmSensoryEngine()
    val view = LocalView.current
    return remember(engine, view) {
        { cue -> engine.play(cue, view) }
    }
}
