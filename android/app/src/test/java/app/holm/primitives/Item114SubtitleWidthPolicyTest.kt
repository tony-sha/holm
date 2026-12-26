package app.holm.primitives

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Item 114 P1 (B-CARD-01): deterministic subtitle-width policy for the
 * projected travel-wish record row.
 *
 * The Robolectric layout test ([Item114RowLayoutRobolectricTest]) measures the
 * REAL Compose constraints and bounds, but Robolectric's android-all jar ships
 * no font files: its Paint/TextMeasurer returns a stub ~1px advance per glyph,
 * so it cannot tell whether CJK text actually overflows. This test closes that
 * gap with a deliberately CONSERVATIVE upper-bound advance model (every class
 * of glyph is assigned an em advance at or above the real Roboto/Noto metrics)
 * applied to the exact FFI-locked subtitle strings, against the real text
 * column widths the Robolectric test asserts (300/333/352dp).
 *
 * Because the model over-estimates width, "upper bound <= column width" is a
 * safe guarantee that the complete subtitle fits (and therefore cannot be
 * ellipsized). The old buggy geometry is reproduced as a control: under the
 * first delivery's single-HStack layout the column starved to ~88dp, which the
 * same bound exceeds - proving the policy would have caught the clipping.
 */
class Item114SubtitleWidthPolicyTest {

    // Exact strings locked by crates/holm-ffi/tests/item114_ffi_compat.rs
    // ("日本京都 · 想去程度 5/5 · 未打卡" / "... 已打卡").
    private val uncheckedSubtitle = "日本京都 · 想去程度 5/5 · 未打卡"
    private val checkedSubtitle = "日本京都 · 想去程度 5/5 · 已打卡"

    // labelSmall in HolmThemeTokens.kt is 11sp / lineHeight 14sp / Medium.
    private val fontSizeSp = 11.0

    // Conservative per-glyph advances in em (all >= real font advances).
    private val hanEm = 1.00 // CJK ideographs are exactly 1em in Noto CJK
    private val fullwidthEm = 1.00
    private val middleDotEm = 0.60 // U+00B7; Roboto advance is ~0.3-0.5em
    private val asciiEm = 0.62 // digits/slash; widest digit ~0.56em
    private val spaceEm = 0.35 // U+0020; Roboto space ~0.25em

    // Extra margin for Medium weight + dp/px rounding + letter spacing.
    private val weightSafety = 1.06

    /** Deliberately pessimistic upper bound of the text width in dp. */
    private fun upperBoundDp(text: String): Double {
        var em = 0.0
        for (ch in text) {
            em += when {
                ch == ' ' -> spaceEm
                ch.code == 0x00B7 -> middleDotEm
                ch.code in 0x4E00..0x9FFF || // CJK Unified Ideographs
                    ch.code in 0x3400..0x4DBF || // Extension A
                    ch.code in 0x3000..0x303F || // CJK symbols/punctuation
                    ch.code in 0xFF00..0xFFEF -> fullwidthEm
                ch.code < 0x80 -> asciiEm // ASCII digits / slash / ...
                else -> hanEm // unknown non-ASCII: assume full-width
            }
        }
        return em * fontSizeSp * weightSafety
    }

    // Real text-column widths: window - 2*16 page padding - 2*14 cardPadding.
    private val columnWidthAt360 = 360 - 2 * 16 - 2 * 14 // 300
    private val columnWidthAt393 = 393 - 2 * 16 - 2 * 14 // 333
    private val columnWidthAt412 = 412 - 2 * 16 - 2 * 14 // 352

    /**
     * First-delivery control geometry (single HStack, spacing 10):
     * card content 328dp at 360; two intrinsic M3 IconButtons ~96dp each
     * (24+24 horizontal ContentPadding + 16 icon + 4 gap + ~28 for two 14sp
     * CJK glyphs); two 10dp gaps; RecordRow then loses 2*14 cardPadding.
     */
    private val oldStarvedColumnAt360 =
        (360 - 2 * 16) - 2 * 96 - 2 * 10 - 2 * 14 // 88

    @Test
    fun locksExactSubtitleLengthAndComposition() {
        assertEquals(21, uncheckedSubtitle.length)
        assertEquals(21, checkedSubtitle.length)
        // The status character is Han in both variants, so widths match.
        assertEquals(upperBoundDp(uncheckedSubtitle), upperBoundDp(checkedSubtitle), 0.001)
    }

    @Test
    fun conservativeBoundIsDeterministic() {
        // 11 Han*1.0 + 2 dots*0.6 + 3 ASCII*0.62 + 5 spaces*0.35 = 15.81em
        // * 11sp * 1.06 safety ~= 184.3dp.
        assertEquals(184.3, upperBoundDp(uncheckedSubtitle), 0.2)
    }

    @Test
    fun completeSubtitleFitsOneLineAtEveryTargetPhoneWidth() {
        val bound = upperBoundDp(uncheckedSubtitle)
        assertTrue(
            "upper bound $bound must fit 360dp column $columnWidthAt360",
            bound <= columnWidthAt360,
        )
        assertTrue(bound <= columnWidthAt393)
        assertTrue(bound <= columnWidthAt412)
        // The tightest target still leaves a wide margin (>= 110dp).
        assertTrue("margin at 360 should be comfortable", columnWidthAt360 - bound >= 110.0)
    }

    @Test
    fun oldStarvedLayoutWouldHaveClippedTheSubtitle() {
        assertEquals(88, oldStarvedColumnAt360)
        assertTrue(
            "the old 88dp column must be narrower than the ${upperBoundDp(uncheckedSubtitle)}dp " +
                "conservative bound, reproducing the P1 clipping",
            upperBoundDp(uncheckedSubtitle) > oldStarvedColumnAt360,
        )
    }
}
