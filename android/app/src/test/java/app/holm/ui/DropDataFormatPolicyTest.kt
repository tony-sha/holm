package app.holm.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/**
 * Item112 D-PICKER-01 parity: file-name classification must match the Apple
 * `DataToIslandDropSheet.loadURL` extension switch so both platforms feed the
 * same parser for the same picked file.
 */
class DropDataFormatPolicyTest {
    @Test
    fun classifiesKnownExtensions() {
        assertEquals(DropDataFormatOption.CSV, DropDataFormatPolicy.formatForFileName("daily.csv"))
        assertEquals(DropDataFormatOption.CSV, DropDataFormatPolicy.formatForFileName("DAILY.CSV"))
        assertEquals(DropDataFormatOption.TSV, DropDataFormatPolicy.formatForFileName("notes.tsv"))
        assertEquals(DropDataFormatOption.JSON_ARRAY, DropDataFormatPolicy.formatForFileName("rows.json"))
    }

    @Test
    fun unknownAndMissingExtensionsFallBackToAuto() {
        assertEquals(DropDataFormatOption.AUTO, DropDataFormatPolicy.formatForFileName("notes.md"))
        assertEquals(DropDataFormatOption.AUTO, DropDataFormatPolicy.formatForFileName("data.txt"))
        assertEquals(DropDataFormatOption.AUTO, DropDataFormatPolicy.formatForFileName("noext"))
        assertEquals(DropDataFormatOption.AUTO, DropDataFormatPolicy.formatForFileName(null))
        assertEquals(DropDataFormatOption.AUTO, DropDataFormatPolicy.formatForFileName(""))
    }

    @Test
    fun titleHintStripsOnlyFinalExtension() {
        assertEquals("daily-expenses-30d", DropDataFormatPolicy.titleHintForFileName("daily-expenses-30d.csv"))
        assertEquals("archive.tar", DropDataFormatPolicy.titleHintForFileName("archive.tar.gz"))
        assertEquals("noext", DropDataFormatPolicy.titleHintForFileName("noext"))
        assertNull(DropDataFormatPolicy.titleHintForFileName(null))
        assertNull(DropDataFormatPolicy.titleHintForFileName("   "))
    }

    @Test
    fun mimeFilterIncludesWildcardFallback() {
        val mime = DropDataFormatPolicy.pickerMimeTypes.toList()
        assert(mime.contains("text/csv"))
        assert(mime.contains("application/json"))
        assert(mime.last() == "*/*")
    }
}
