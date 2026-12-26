package app.holm.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Item112 P1 regression: re-picking a source must reset every derived field and
 * make the new source require its own preview. The UI must never show source A's
 * preview/name/theme while committing source B.
 */
class DropImportSessionStateTest {

    private fun preview(
        suggestedName: String = "Expenses",
        suggestedTheme: String = "native",
        suggestedPrimitive: String = "list",
    ) = DropDataPreviewUi(
        detectedFormat = DropDataFormatOption.CSV,
        suggestedName = suggestedName,
        suggestedTheme = suggestedTheme,
        suggestedPrimitive = suggestedPrimitive,
        rowCount = 30,
        columnHeaders = listOf("date", "category", "amount"),
        fields = emptyList(),
        previewRows = emptyList(),
        warnings = emptyList(),
    )

    private fun fileSource(tag: String) = DropDataSourcePayload.Bytes(
        data = "data-$tag".toByteArray(),
        format = DropDataFormatOption.CSV,
        titleHint = tag,
    )

    @Test
    fun pickAPreviewEditThenPickB_resetsAllDerivedStateAndRequiresPreview() {
        val sourceA = fileSource("A")
        val sourceB = fileSource("B")

        var session = DropImportSession.initial(sourceA, revision = 1L)

        // First generation seeds name/theme/primitive from engine suggestions.
        session = DropImportSession.previewStarted(session)
        session = DropImportSession.previewSucceeded(
            session,
            preview("A expenses", "swiss_brutal", "kanban_board"),
            applySuggestions = true,
        )
        assertEquals("A expenses", session.nameDraft)
        assertEquals("swiss_brutal", session.themeId)
        assertEquals("kanban_board", session.primitiveId)
        assertTrue(session.previewCurrent)
        assertTrue(session.canCommit)

        // User customizes the draft before switching sources.
        session = DropImportSession.nameChanged(session, "My edited name")
        session = DropImportSession.themeSelected(session, "editorial_paper")
        session = DropImportSession.primitiveSelected(session, "chart")
        assertEquals("My edited name", session.nameDraft)

        // Re-pick B: every derived/transient field resets synchronously.
        session = DropImportSession.selectSource(session, sourceB, revision = 2L)

        assertSame(sourceB, session.source)
        assertEquals(2L, session.sourceRevision)
        assertNull(session.preview)
        assertNull(session.previewRevision)
        assertEquals("", session.nameDraft)
        assertEquals(DropImportSessionState.DEFAULT_THEME_ID, session.themeId)
        assertEquals(DropImportSessionState.DEFAULT_PRIMITIVE_ID, session.primitiveId)
        assertFalse(session.busy)
        assertNull(session.errorMessage)
        assertTrue(session.needsPreview)
        assertFalse(session.previewCurrent)
        assertFalse(session.canCommit)
    }

    @Test
    fun commitGateOpensOnlyAfterPreviewForTheCurrentSource() {
        val sourceA = fileSource("A")
        val sourceB = fileSource("B")

        var session = DropImportSession.initial(sourceA, revision = 1L)
        session = DropImportSession.previewSucceeded(
            DropImportSession.previewStarted(session),
            preview("A"),
            applySuggestions = true,
        )
        assertTrue(session.canCommit)

        session = DropImportSession.selectSource(session, sourceB, revision = 2L)
        // Create is unavailable until B has its own preview.
        assertFalse(session.canCommit)

        session = DropImportSession.previewStarted(session)
        assertFalse(session.canCommit) // busy
        session = DropImportSession.previewSucceeded(
            session,
            preview("B expenses", "bento_glass", "timeline"),
            applySuggestions = true,
        )
        assertTrue(session.previewCurrent)
        assertTrue(session.canCommit)
        assertSame(sourceB, session.source)
        assertEquals("B expenses", session.nameDraft)
        assertEquals("bento_glass", session.themeId)
        assertEquals("timeline", session.primitiveId)

        session = DropImportSession.nameChanged(session, "  B island  ")
        assertEquals("B island", session.commitNameOverride)
    }

    @Test
    fun equalFolderPayloadAtNewRevisionStillResetsForContentChange() {
        // MarkdownFolder is a data class: the same path compares equal, but a
        // re-pick after folder contents changed must still invalidate state.
        val folder = DropDataSourcePayload.MarkdownFolder("/tmp/notes")

        var session = DropImportSession.initial(folder, revision = 1L)
        session = DropImportSession.previewSucceeded(
            DropImportSession.previewStarted(session),
            preview("Notes", "washi_journal", "list"),
            applySuggestions = true,
        )
        assertTrue(session.previewCurrent)

        session = DropImportSession.selectSource(session, folder, revision = 2L)
        assertSame(folder, session.source)
        assertTrue(session.needsPreview)
        assertNull(session.preview)
        assertEquals("", session.nameDraft)
        assertEquals("native", session.themeId)
        assertEquals("list", session.primitiveId)
    }

    @Test
    fun overrideRepreviewKeepsUserChoicesAndPreviewStaysCurrent() {
        var session = DropImportSession.initial(fileSource("A"), revision = 1L)
        session = DropImportSession.previewSucceeded(
            DropImportSession.previewStarted(session),
            preview("A", "native", "list"),
            applySuggestions = true,
        )
        session = DropImportSession.themeSelected(session, "cyber_telemetry")
        session = DropImportSession.previewStarted(session)
        assertTrue(session.busy)
        // Old preview remains rendered/current while the override reload runs.
        assertTrue(session.previewCurrent)
        session = DropImportSession.previewSucceeded(
            session,
            preview("A", "cyber_telemetry", "list"),
            applySuggestions = false,
        )
        assertEquals("cyber_telemetry", session.themeId)
        assertEquals("A", session.nameDraft)
        assertTrue(session.previewCurrent)
        assertFalse(session.busy)
    }

    @Test
    fun failedInitialPreviewExposesErrorAndStillRequiresPreview() {
        var session = DropImportSession.initial(fileSource("A"), revision = 1L)
        session = DropImportSession.previewStarted(session)
        session = DropImportSession.previewFailed(session, "bad csv")
        assertFalse(session.busy)
        assertEquals("bad csv", session.errorMessage)
        assertTrue(session.needsPreview)
        assertFalse(session.canCommit)

        // A later successful retry clears the error and opens the commit gate.
        session = DropImportSession.previewSucceeded(
            DropImportSession.previewStarted(session),
            preview("A"),
            applySuggestions = true,
        )
        assertNull(session.errorMessage)
        assertTrue(session.canCommit)
    }

    @Test
    fun staleRevisionPreviewIsNeverCurrent() {
        val session = DropImportSessionState(
            source = fileSource("B"),
            sourceRevision = 2L,
            preview = preview("A"),
            previewRevision = 1L,
        )
        assertFalse(session.previewCurrent)
        assertTrue(session.needsPreview)
        assertFalse(session.canCommit)
    }
}
