package app.holm.ui

import android.content.Context
import android.provider.Settings
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext

/**
 * Unified Reduce Motion helper shared across Holm v0.5.0 animations (INV-11).
 *
 * Reads `Settings.Global.ANIMATOR_DURATION_SCALE`; when `0f`, spring bounces,
 * particle bursts, 3D flips, charge rings, and vinyl spins degrade to instant
 * or subtle fade transitions.
 */
object HolmReducedMotion {
    fun isEnabled(context: Context): Boolean {
        return try {
            val scale = Settings.Global.getFloat(
                context.contentResolver,
                Settings.Global.ANIMATOR_DURATION_SCALE,
                1f
            )
            scale == 0f
        } catch (_: Throwable) {
            false
        }
    }

    fun durationMillis(standardMs: Int, reduceMotion: Boolean): Int {
        return if (reduceMotion) 0 else standardMs
    }

    fun gentleDurationMillis(
        standardMs: Int,
        reduceMotion: Boolean,
        fallbackMs: Int = 120
    ): Int {
        return if (reduceMotion) fallbackMs else standardMs
    }
}

@Composable
fun rememberHolmReducedMotion(): Boolean {
    val context = LocalContext.current
    return remember(context) { HolmReducedMotion.isEnabled(context) }
}
