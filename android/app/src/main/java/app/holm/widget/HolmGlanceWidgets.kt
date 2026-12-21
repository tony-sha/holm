package app.holm.widget

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.LocalContext
import androidx.glance.action.clickable
import androidx.glance.appwidget.action.actionStartActivity
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import androidx.glance.appwidget.LinearProgressIndicator
import androidx.glance.appwidget.cornerRadius
import androidx.glance.appwidget.provideContent
import androidx.glance.appwidget.updateAll
import androidx.glance.background
import androidx.glance.layout.Alignment
import androidx.glance.layout.Column
import androidx.glance.layout.Row
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.height
import androidx.glance.layout.padding
import androidx.glance.layout.width
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextStyle
import app.holm.MainActivity
import app.holm.R

private fun openIslandIntent(context: Context, islandId: String, quickLog: Boolean = false): Intent {
    val uri = if (quickLog) {
        Uri.parse("holm://island/$islandId/quick-log")
    } else {
        Uri.parse("holm://island/$islandId")
    }
    return Intent(context, MainActivity::class.java).apply {
        action = Intent.ACTION_VIEW
        data = uri
        flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
    }
}

class HolmSmallWidget : GlanceAppWidget() {
    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val snapshot = WidgetSnapshotStore.read(context)
        provideContent {
            GlanceTheme {
                SmallWidgetContent(snapshot)
            }
        }
    }
}

class HolmSmallWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = HolmSmallWidget()
}

class HolmMediumWidget : GlanceAppWidget() {
    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val snapshot = WidgetSnapshotStore.read(context)
        provideContent {
            GlanceTheme {
                MediumWidgetContent(snapshot)
            }
        }
    }
}

class HolmMediumWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = HolmMediumWidget()
}

@Composable
private fun SmallWidgetContent(snapshot: WidgetSnapshot?) {
    val context = LocalContext.current
    val island = snapshot?.pinnedIsland
    val targetId = island?.id ?: "home"
    Column(
        modifier = GlanceModifier
            .fillMaxSize()
            .background(GlanceTheme.colors.surface)
            .cornerRadius(16.dp)
            .clickable(actionStartActivity(openIslandIntent(context, targetId)))
            .padding(14.dp),
        verticalAlignment = Alignment.Vertical.Top,
    ) {
        if (island == null) {
            Text(
                text = context.getString(R.string.app_name),
                style = TextStyle(
                    color = GlanceTheme.colors.onSurface,
                    fontSize = 15.sp,
                    fontWeight = FontWeight.Bold,
                ),
            )
            Spacer(GlanceModifier.height(6.dp))
            Text(
                text = context.getString(R.string.widget_empty_hint),
                style = TextStyle(
                    color = GlanceTheme.colors.onSurfaceVariant,
                    fontSize = 12.sp,
                ),
                maxLines = 3,
            )
        } else {
            Text(
                text = island.name,
                style = TextStyle(
                    color = GlanceTheme.colors.onSurface,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Medium,
                ),
                maxLines = 1,
            )
            Spacer(GlanceModifier.defaultWeight())
            val primary = island.metrics.firstOrNull()
            if (primary != null) {
                Text(
                    text = primary.value,
                    style = TextStyle(
                        color = GlanceTheme.colors.primary,
                        fontSize = 24.sp,
                        fontWeight = FontWeight.Bold,
                    ),
                    maxLines = 1,
                )
                Text(
                    text = primary.label,
                    style = TextStyle(
                        color = GlanceTheme.colors.onSurfaceVariant,
                        fontSize = 11.sp,
                    ),
                    maxLines = 1,
                )
            } else {
                Text(
                    text = island.pillText,
                    style = TextStyle(
                        color = GlanceTheme.colors.primary,
                        fontSize = 16.sp,
                        fontWeight = FontWeight.Bold,
                    ),
                    maxLines = 2,
                )
            }
            island.progressRatio?.let { ratio ->
                Spacer(GlanceModifier.height(6.dp))
                LinearProgressIndicator(
                    progress = ratio.coerceIn(0f, 1f),
                    modifier = GlanceModifier.fillMaxWidth().height(5.dp),
                    color = GlanceTheme.colors.primary,
                    backgroundColor = GlanceTheme.colors.surfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun MediumWidgetContent(snapshot: WidgetSnapshot?) {
    val context = LocalContext.current
    val island = snapshot?.pinnedIsland
    val targetId = island?.id ?: "home"
    Column(
        modifier = GlanceModifier
            .fillMaxSize()
            .background(GlanceTheme.colors.surface)
            .cornerRadius(16.dp)
            .clickable(actionStartActivity(openIslandIntent(context, targetId)))
            .padding(14.dp),
    ) {
        if (island == null) {
            Text(
                text = context.getString(R.string.widget_title_medium),
                style = TextStyle(
                    color = GlanceTheme.colors.onSurface,
                    fontSize = 15.sp,
                    fontWeight = FontWeight.Bold,
                ),
            )
            Spacer(GlanceModifier.height(4.dp))
            Text(
                text = context.getString(R.string.widget_empty_hint),
                style = TextStyle(
                    color = GlanceTheme.colors.onSurfaceVariant,
                    fontSize = 12.sp,
                ),
                maxLines = 2,
            )
        } else {
            Row(
                modifier = GlanceModifier.fillMaxWidth(),
                verticalAlignment = Alignment.Vertical.CenterVertically,
            ) {
                Column(modifier = GlanceModifier.defaultWeight()) {
                    Text(
                        text = island.name,
                        style = TextStyle(
                            color = GlanceTheme.colors.onSurface,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Bold,
                        ),
                        maxLines = 1,
                    )
                    Text(
                        text = island.pillText,
                        style = TextStyle(
                            color = GlanceTheme.colors.onSurfaceVariant,
                            fontSize = 11.sp,
                        ),
                        maxLines = 1,
                    )
                }
                island.progressRatio?.let { ratio ->
                    Text(
                        text = "${(ratio.coerceIn(0f, 1f) * 100).toInt()}%",
                        style = TextStyle(
                            color = GlanceTheme.colors.primary,
                            fontSize = 13.sp,
                            fontWeight = FontWeight.Bold,
                        ),
                    )
                }
            }

            if (island.metrics.isNotEmpty()) {
                Spacer(GlanceModifier.height(8.dp))
                Row(modifier = GlanceModifier.fillMaxWidth()) {
                    island.metrics.take(2).forEachIndexed { idx, metric ->
                        if (idx > 0) Spacer(GlanceModifier.width(8.dp))
                        Column(
                            modifier = GlanceModifier
                                .defaultWeight()
                                .background(GlanceTheme.colors.surfaceVariant)
                                .cornerRadius(10.dp)
                                .padding(horizontal = 10.dp, vertical = 6.dp),
                        ) {
                            Text(
                                text = metric.label,
                                style = TextStyle(
                                    color = GlanceTheme.colors.onSurfaceVariant,
                                    fontSize = 10.sp,
                                ),
                                maxLines = 1,
                            )
                            Text(
                                text = metric.value,
                                style = TextStyle(
                                    color = GlanceTheme.colors.onSurface,
                                    fontSize = 16.sp,
                                    fontWeight = FontWeight.Bold,
                                ),
                                maxLines = 1,
                            )
                        }
                    }
                }
            }

            island.progressRatio?.let { ratio ->
                Spacer(GlanceModifier.height(8.dp))
                LinearProgressIndicator(
                    progress = ratio.coerceIn(0f, 1f),
                    modifier = GlanceModifier.fillMaxWidth().height(5.dp),
                    color = GlanceTheme.colors.primary,
                    backgroundColor = GlanceTheme.colors.surfaceVariant,
                )
            }

            Spacer(GlanceModifier.defaultWeight())
            Row(
                modifier = GlanceModifier.fillMaxWidth(),
                horizontalAlignment = Alignment.Horizontal.End,
            ) {
                Text(
                    text = context.getString(R.string.widget_quick_log_button),
                    style = TextStyle(
                        color = GlanceTheme.colors.onPrimary,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Medium,
                    ),
                    modifier = GlanceModifier
                        .background(GlanceTheme.colors.primary)
                        .cornerRadius(8.dp)
                        .clickable(actionStartActivity(openIslandIntent(context, island.id, quickLog = true)))
                        .padding(horizontal = 12.dp, vertical = 6.dp),
                )
            }
        }
    }
}

object HolmWidgetUpdater {
    suspend fun updateSnapshotAndRefresh(context: Context, snapshot: WidgetSnapshot) {
        WidgetSnapshotStore.write(context, snapshot)
        runCatching {
            HolmSmallWidget().updateAll(context.applicationContext)
            HolmMediumWidget().updateAll(context.applicationContext)
        }
    }
}
