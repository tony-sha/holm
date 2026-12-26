package app.holm.ui

/**
 * Pure, JVM-testable session state for [DataToIslandSheet].
 *
 * Item112 P1: the sheet previously reset only `activeInput` when a second
 * source arrived while `preview`, the island-name draft, theme and primitive
 * were unkeyed `remember` values that survived. A re-pick could therefore show
 * source A's preview/name/theme while the Create button committed source B.
 *
 * Every SAF delivery bumps `sourceRevision` in the ViewModel (so even a
 * structurally equal payload such as the same Markdown folder re-picked after
 * its contents changed is a new revision), and [DropImportSession.selectSource]
 * returns a fresh session with all derived state invalidated. The UI renders a
 * preview only when [DropImportSessionState.previewCurrent] and commit is gated
 * on [DropImportSessionState.canCommit], making an A-preview/B-commit mismatch
 * impossible.
 */
data class DropImportSessionState(
    val source: DropDataSourcePayload? = null,
    val sourceRevision: Long = 0L,
    val preview: DropDataPreviewUi? = null,
    /** Revision the current [preview] was generated for; null until first success. */
    val previewRevision: Long? = null,
    val nameDraft: String = "",
    val themeId: String = DEFAULT_THEME_ID,
    val primitiveId: String = DEFAULT_PRIMITIVE_ID,
    val busy: Boolean = false,
    val errorMessage: String? = null,
) {
    val hasSource: Boolean get() = source != null

    /** The displayed preview was produced for exactly the current source revision. */
    val previewCurrent: Boolean
        get() = preview != null && previewRevision == sourceRevision

    /** A source is present but no preview exists for it yet. */
    val needsPreview: Boolean get() = source != null && !previewCurrent

    /** Create is allowed only after the user has seen the current source's preview. */
    val canCommit: Boolean get() = source != null && previewCurrent && !busy

    val commitNameOverride: String? get() = nameDraft.trim().ifEmpty { null }

    companion object {
        const val DEFAULT_THEME_ID = "native"
        const val DEFAULT_PRIMITIVE_ID = "list"
    }
}

/**
 * Reducer-style transitions for [DropImportSessionState]. No Android/Compose
 * dependencies so the full source-switch invariant is unit-testable on the JVM.
 */
object DropImportSession {
    /** Session for a freshly opened sheet (no source yet). */
    fun initial(source: DropDataSourcePayload?, revision: Long): DropImportSessionState =
        DropImportSessionState(source = source, sourceRevision = revision)

    /**
     * A new picked source (file A→B, file→folder, cancel→reselect, or the
     * same path re-picked after content changed). All preview-derived drafts
     * and transient status are reset; the new source must be previewed.
     */
    fun selectSource(
        state: DropImportSessionState,
        source: DropDataSourcePayload,
        revision: Long,
    ): DropImportSessionState =
        DropImportSessionState(source = source, sourceRevision = revision)

    fun previewStarted(state: DropImportSessionState): DropImportSessionState =
        state.copy(busy = true, errorMessage = null)

    /**
     * @param applySuggestions true for the first generation for a source,
     * when name/theme/primitive are seeded from the engine suggestion. An
     * override re-preview keeps the user's current choices.
     */
    fun previewSucceeded(
        state: DropImportSessionState,
        preview: DropDataPreviewUi,
        applySuggestions: Boolean,
    ): DropImportSessionState = state.copy(
        busy = false,
        preview = preview,
        previewRevision = state.sourceRevision,
        errorMessage = null,
        nameDraft = if (applySuggestions) preview.suggestedName else state.nameDraft,
        themeId = if (applySuggestions) preview.suggestedTheme else state.themeId,
        primitiveId = if (applySuggestions) preview.suggestedPrimitive else state.primitiveId,
    )

    fun previewFailed(state: DropImportSessionState, message: String): DropImportSessionState =
        state.copy(busy = false, errorMessage = message)

    fun commitStarted(state: DropImportSessionState): DropImportSessionState =
        state.copy(busy = true, errorMessage = null)

    fun commitFailed(state: DropImportSessionState, message: String): DropImportSessionState =
        state.copy(busy = false, errorMessage = message)

    fun nameChanged(state: DropImportSessionState, name: String): DropImportSessionState =
        state.copy(nameDraft = name)

    fun themeSelected(state: DropImportSessionState, themeId: String): DropImportSessionState =
        state.copy(themeId = themeId)

    fun primitiveSelected(state: DropImportSessionState, primitiveId: String): DropImportSessionState =
        state.copy(primitiveId = primitiveId)
}
