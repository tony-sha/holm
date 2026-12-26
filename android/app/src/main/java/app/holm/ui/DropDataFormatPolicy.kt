package app.holm.ui

/**
 * Pure extension -> drop-data format classification used by the SAF picker
 * wiring for the "data -> island" sheet (D-PICKER-01 Android parity).
 *
 * Mirrors Apple `DataToIslandDropSheet.loadURL`: `.csv` -> CSV, `.tsv` ->
 * TSV, `.json` -> JSON array, anything else -> AUTO (the Rust parser sniffs
 * it). Keeping this pure lets the mapping be covered by plain JVM unit tests.
 */
object DropDataFormatPolicy {
    fun formatForFileName(fileName: String?): DropDataFormatOption {
        val extension = fileName
            ?.substringAfterLast('.', missingDelimiterValue = "")
            ?.lowercase()
            .orEmpty()
        return when (extension) {
            "csv" -> DropDataFormatOption.CSV
            "tsv" -> DropDataFormatOption.TSV
            "json" -> DropDataFormatOption.JSON_ARRAY
            else -> DropDataFormatOption.AUTO
        }
    }

    /** File name without its final extension, used as the island title hint. */
    fun titleHintForFileName(fileName: String?): String? {
        if (fileName.isNullOrBlank()) return null
        val dot = fileName.lastIndexOf('.')
        return if (dot > 0) fileName.substring(0, dot) else fileName
    }

    /**
     * MIME filters for `OpenDocument`. The wildcard MIME type stays as the
     * last resort so pickers that cannot classify CSV/TSV still expose files.
     */
    val pickerMimeTypes: Array<String> = arrayOf(
        "text/csv",
        "text/tab-separated-values",
        "application/json",
        "text/plain",
        "text/markdown",
        "*/*",
    )
}
