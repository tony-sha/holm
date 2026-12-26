package app.holm.core

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import java.io.File

/**
 * Bridges Storage Access Framework document/tree URIs to the path-based Rust
 * FFI APIs, which require a real filesystem path.
 *
 * The data->island folder flow is read-only: the picked tree is copied into
 * the app cache and the staging root is handed to
 * `createIslandFromMarkdownFolder` / `previewMarkdownFolderToIsland`. No
 * write-back into the user's tree is attempted here (two-way Markdown sync via
 * SAF needs DocumentFile write support and is a separate, pre-existing gap).
 */
object SafTreeImport {
    data class StagedTree(val root: File, val fileCount: Int)

    fun readDocumentBytes(context: Context, uri: Uri): ByteArray =
        context.contentResolver.openInputStream(uri)?.use { it.readBytes() }
            ?: throw IllegalStateException("Cannot open selected file")

    fun displayName(context: Context, uri: Uri): String? = runCatching {
        context.contentResolver.query(
            uri,
            arrayOf(OpenableColumns.DISPLAY_NAME),
            null,
            null,
            null,
        )?.use { cursor ->
            if (cursor.moveToFirst()) cursor.getString(0) else null
        }
    }.getOrNull()

    /** Copies every file under [treeUri] into a fresh cache staging directory. */
    fun stageTree(context: Context, treeUri: Uri): StagedTree {
        val stagingRoot = File(context.cacheDir, "saf-imports/data-to-island")
        // Prune earlier staging trees so repeated imports cannot grow the cache.
        stagingRoot.listFiles()?.forEach { it.deleteRecursively() }
        val target = File(stagingRoot, "tree-${System.currentTimeMillis()}")
        check(target.mkdirs()) { "Cannot create staging directory: $target" }

        val rootDocId = DocumentsContract.getTreeDocumentId(treeUri)
        val fileCount = copyChildren(context, treeUri, rootDocId, target)
        return StagedTree(target, fileCount)
    }

    private fun copyChildren(
        context: Context,
        treeUri: Uri,
        parentDocId: String,
        targetDir: File,
    ): Int {
        var files = 0
        val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, parentDocId)
        val projection = arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_MIME_TYPE,
        )
        context.contentResolver.query(childrenUri, projection, null, null, null)?.use { cursor ->
            val idCol = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
            val nameCol = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
            val mimeCol = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_MIME_TYPE)
            while (cursor.moveToNext()) {
                val docId = cursor.getString(idCol) ?: continue
                val rawName = cursor.getString(nameCol) ?: continue
                val mime = cursor.getString(mimeCol)
                val safeName = sanitizeName(rawName)
                val childTarget = File(targetDir, safeName)
                if (mime == DocumentsContract.Document.MIME_TYPE_DIR) {
                    if (childTarget.mkdirs()) {
                        files += copyChildren(context, treeUri, docId, childTarget)
                    }
                } else {
                    val docUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, docId)
                    val copied = runCatching {
                        context.contentResolver.openInputStream(docUri)?.use { input ->
                            childTarget.outputStream().use { output -> input.copyTo(output) }
                        }
                    }.isSuccess
                    if (copied) files += 1
                }
            }
        }
        return files
    }

    /** Defence-in-depth against provider-supplied names escaping the staging dir. */
    private fun sanitizeName(raw: String): String {
        val base = raw.substringAfterLast('/').substringAfterLast('\\')
        return base.replace("..", "_").ifBlank { "file-${System.nanoTime()}" }
    }
}
