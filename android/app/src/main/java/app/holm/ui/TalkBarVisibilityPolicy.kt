package app.holm.ui

/**
 * Item 103: pure visibility gate for the bottom-anchored `AgentTalkBar` on the
 * island screen and Today Space.
 *
 * Both bottom bars share `viewModel.agentSession` with the prompt input embedded
 * in [app.holm.shaper.ShaperSheet]. While the Shaper sheet is open the two input
 * surfaces would mirror one session, so the bottom bar (and its 112.dp scroll
 * placeholder) must be hidden. The agent running phase is intentionally not an
 * input: the shared session keeps streaming inside the sheet.
 */
object TalkBarVisibilityPolicy {
    /**
     * @return `true` when the bottom talk bar / bottom placeholder should be
     * composed. [showShaperSheet] is the root `UiState.showShaperSheet` flag.
     */
    fun shouldShowBottomTalkBar(showShaperSheet: Boolean): Boolean = !showShaperSheet
}
