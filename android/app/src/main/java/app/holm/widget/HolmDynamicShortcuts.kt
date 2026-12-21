package app.holm.widget

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.core.content.pm.ShortcutInfoCompat
import androidx.core.content.pm.ShortcutManagerCompat
import androidx.core.graphics.drawable.IconCompat
import app.holm.MainActivity
import app.holm.R
import uniffi.holm_ffi.FfiIslandSummary

/**
 * Publishes up to 3 dynamic launcher shortcuts mirroring the user's top-ordered islands.
 */
object HolmDynamicShortcuts {
    private const val MAX_DYNAMIC_SHORTCUTS = 3

    fun publish(context: Context, islands: List<FfiIslandSummary>) {
        val appContext = context.applicationContext
        val shortcuts = islands.take(MAX_DYNAMIC_SHORTCUTS).map { island ->
            val openIntent = Intent(appContext, MainActivity::class.java).apply {
                action = Intent.ACTION_VIEW
                data = Uri.parse("holm://island/${island.islandId}")
                flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
            }
            ShortcutInfoCompat.Builder(appContext, "island_${island.islandId}")
                .setShortLabel(island.name.take(20).ifBlank { appContext.getString(R.string.app_name) })
                .setLongLabel(island.name.ifBlank { appContext.getString(R.string.app_name) })
                .setIcon(IconCompat.createWithResource(appContext, R.drawable.ic_holm_logo))
                .setIntent(openIntent)
                .build()
        }
        runCatching {
            ShortcutManagerCompat.setDynamicShortcuts(appContext, shortcuts)
        }
    }
}
