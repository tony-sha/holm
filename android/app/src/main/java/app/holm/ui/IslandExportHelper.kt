package app.holm.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import androidx.core.content.FileProvider
import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiResolvedArena
import java.io.File

/**
 * Deterministic clean plain-text card builder and Android `FileProvider` share helper
 * for Handoff Island (`weekend_handoff`), Object Afterlife (`object_afterlife`), and any island.
 *
 * Strictly guarantees:
 * - Zero internal IDs (`record_id`, `island_id`, `rev_id`)
 * - Zero 64-hex private attachment hashes
 */
object IslandExportHelper {
    private val HEX_64_REGEX = Regex("\\b[a-fA-F0-9]{64}\\b")
    private val INTERNAL_ID_REGEX = Regex("\\b(?:rec|rev|isl|rt)_[A-Za-z0-9_-]{6,}\\b")

    val QUICK_EXPORT_ISLAND_IDS: Set<String> = setOf("weekend_handoff", "object_afterlife")

    fun buildPlainTextSummary(
        islandName: String,
        arena: FfiResolvedArena?,
        isChinese: Boolean,
    ): String {
        val sb = StringBuilder()
        sb.appendLine(islandName.trim())
        sb.appendLine("──────────")
        if (arena == null) {
            return sanitizeLine(sb.toString())
        }
        val lines = mutableListOf<String>()
        for (node in arena.nodes) {
            when (val k = node.kind) {
                is FfiFlatNodeKind.Section -> {
                    k.title?.takeIf { it.isNotBlank() }?.let { title ->
                        lines.add("\n【${sanitizeLine(title)}】")
                    }
                }
                is FfiFlatNodeKind.KanbanBoard -> {
                    val grouped = k.items.groupBy { it.columnKey }
                    for (col in k.columns) {
                        val items = grouped[col.key].orEmpty()
                        if (items.isEmpty()) continue
                        lines.add("${sanitizeLine(col.label)} (${items.size}):")
                        for (item in items) {
                            val sub = item.subtitle?.takeIf { it.isNotBlank() }?.let { " — ${sanitizeLine(it)}" }.orEmpty()
                            val trail = item.trailing?.takeIf { it.isNotBlank() }?.let { " [${sanitizeLine(it)}]" }.orEmpty()
                            lines.add("  • ${sanitizeLine(item.title)}$trail$sub")
                        }
                    }
                }
                is FfiFlatNodeKind.CoverShelf -> {
                    for (item in k.items) {
                        val badge = item.badge?.takeIf { it.isNotBlank() }?.let { " [${sanitizeLine(it)}]" }.orEmpty()
                        val sub = item.subtitle?.takeIf { it.isNotBlank() }?.let { " — ${sanitizeLine(it)}" }.orEmpty()
                        lines.add("• ${sanitizeLine(item.title)}$badge$sub")
                    }
                }
                is FfiFlatNodeKind.RecordRow -> {
                    val badge = k.badge?.takeIf { it.isNotBlank() }?.let { "[${sanitizeLine(it)}] " }.orEmpty()
                    val sub = k.subtitle?.takeIf { it.isNotBlank() }?.let { " — ${sanitizeLine(it)}" }.orEmpty()
                    val trail = k.trailing?.takeIf { it.isNotBlank() }?.let { " (${sanitizeLine(it)})" }.orEmpty()
                    lines.add("• $badge${sanitizeLine(k.title)}$trail$sub")
                }
                is FfiFlatNodeKind.Timeline -> {
                    for (entry in k.entries.take(15)) {
                        val sub = entry.subtitle?.takeIf { it.isNotBlank() }?.let { " — ${sanitizeLine(it)}" }.orEmpty()
                        lines.add("• ${sanitizeLine(entry.dateLabel)} ${sanitizeLine(entry.title)}$sub")
                    }
                }
                else -> Unit
            }
        }
        val deduplicated = lines.distinct()
        if (deduplicated.isEmpty()) {
            sb.appendLine(if (isChinese) "暂无记录" else "No entries yet")
        } else {
            deduplicated.forEach { sb.appendLine(it) }
        }
        return sb.toString().trim()
    }

    fun sanitizeLine(raw: String): String {
        var cleaned = HEX_64_REGEX.replace(raw, "")
        cleaned = INTERNAL_ID_REGEX.replace(cleaned, "")
        return cleaned.replace(Regex("[ \\t]+"), " ").trim()
    }

    fun copyToClipboard(context: Context, label: String, text: String): Boolean = runCatching {
        val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return false
        cm.setPrimaryClip(ClipData.newPlainText(label, text))
        true
    }.getOrDefault(false)

    fun sharePlainText(context: Context, title: String, text: String): Boolean = runCatching {
        val intent = Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_SUBJECT, title)
            putExtra(Intent.EXTRA_TEXT, text)
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        context.startActivity(Intent.createChooser(intent, title).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        true
    }.getOrDefault(false)

    /**
     * Writes an offline single-file HTML archive into `cacheDir/exports/` (declared in
     * `res/xml/file_paths.xml`) and opens Android's native share sheet via `FileProvider`.
     */
    fun shareHtmlFile(context: Context, fileName: String, htmlContent: String, chooserTitle: String): Boolean = runCatching {
        val exportDir = File(context.cacheDir, "exports").apply { mkdirs() }
        val safeName = fileName.replace(Regex("[^A-Za-z0-9._-]"), "_").ifBlank { "holm-card.html" }
        val outFile = File(exportDir, safeName)
        outFile.writeText(htmlContent, Charsets.UTF_8)
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", outFile)
        val intent = Intent(Intent.ACTION_SEND).apply {
            type = "text/html"
            putExtra(Intent.EXTRA_STREAM, uri)
            putExtra(Intent.EXTRA_SUBJECT, chooserTitle)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        context.startActivity(Intent.createChooser(intent, chooserTitle).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        true
    }.getOrDefault(false)
}
