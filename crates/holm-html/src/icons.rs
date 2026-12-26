/// Renders a crisp, minimal inline SVG icon mapped from whitelisted SF Symbol names.
/// Zero external CDN or icon font dependencies.
#[must_use]
pub fn render_icon_svg(icon_name: &str, class: &str) -> String {
    let body = icon_svg_body(icon_name);
    format!(
        "<svg class=\"{class}\" viewBox=\"0 0 24 24\" width=\"16\" height=\"16\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.8\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\">{body}</svg>"
    )
}

fn icon_svg_body(name: &str) -> &'static str {
    match name {
        "plus" | "plus.circle" | "plus.circle.fill" => {
            "<path d=\"M12 5v14M5 12h14\"/>"
        }
        "minus" | "minus.circle" => "<path d=\"M5 12h14\"/>",
        "trash" | "trash.fill" => {
            "<path d=\"M3 6h18M8 6V4h8v2M19 6l-1 14H6L5 6M10 11v6M14 11v6\"/>"
        }
        "pencil" | "square.and.pencil" => {
            "<path d=\"M12 20h9M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z\"/>"
        }
        "checkmark" | "checkmark.circle" | "checkmark.circle.fill" => {
            "<path d=\"m5 13 4 4L19 7\"/>"
        }
        "xmark" | "xmark.circle" => "<path d=\"M18 6 6 18M6 6l12 12\"/>",
        "chevron.left" => "<path d=\"m15 18-6-6 6-6\"/>",
        "chevron.right" => "<path d=\"m9 18 6-6-6-6\"/>",
        "chevron.up" => "<path d=\"m18 15-6-6-6 6\"/>",
        "chevron.down" => "<path d=\"m6 9 6 6 6-6\"/>",
        "magnifyingglass" => {
            "<circle cx=\"11\" cy=\"11\" r=\"7\"/><path d=\"m21 21-4.35-4.35\"/>"
        }
        "cup.and.saucer" | "cup.and.saucer.fill" | "mug" | "mug.fill"
        | "takeoutbag.and.cup.and.straw" | "takeoutbag.and.cup.and.straw.fill" => {
            "<path d=\"M17 8h1a4 4 0 1 1 0 8h-1M3 8h14v9a4 4 0 0 1-4 4H7a4 4 0 0 1-4-4Z\"/><path d=\"M6 2v3M10 2v3M14 2v3\"/>"
        }
        "yensign.circle" | "yensign.circle.fill" => {
            "<circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"m9 7 3 5 3-5M12 12v6M8.5 13h7M8.5 15.5h7\"/>"
        }
        "dollarsign.circle" | "dollarsign.circle.fill" => {
            "<circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"M12 6v12M15 9.5c0-1.4-1.3-2.5-3-2.5s-3 1.1-3 2.5 1.3 2 3 2.5 3 1.1 3 2.5-1.3 2.5-3 2.5-3-1.1-3-2.5\"/>"
        }
        "figure.run" | "figure.walk" | "figure.mind.and.body" | "dumbbell" | "dumbbell.fill" => {
            "<path d=\"M6.5 6.5v11M17.5 6.5v11M3.5 9v6M20.5 9v6M6.5 12h11\"/>"
        }
        "chart.bar" | "chart.bar.fill" => {
            "<path d=\"M4 20h16M7 16v-5M12 16V7M17 16v-8\"/>"
        }
        "chart.pie" | "chart.pie.fill" => {
            "<path d=\"M21 12A9 9 0 1 1 12 3v9Z\"/><path d=\"M12 3a9 9 0 0 1 9 9h-9Z\"/>"
        }
        "chart.line.uptrend.xyaxis" => {
            "<path d=\"M3 20h18M4 16l5-5 4 4 7-8\"/>"
        }
        "flame" | "flame.fill" => {
            "<path d=\"M12 2c2 3 5 5.5 5 10a5 5 0 0 1-10 0c0-2.5 1.5-4.5 2.5-6 .5 1.5 1.5 2 2.5 2-1-2 0-4 0-6Z\"/>"
        }
        "bolt" | "bolt.fill" => "<path d=\"M13 2 4 14h7l-1 8 9-12h-7l1-8Z\"/>",
        "calendar" => {
            "<rect x=\"3\" y=\"5\" width=\"18\" height=\"16\" rx=\"2\"/><path d=\"M16 3v4M8 3v4M3 10h18\"/>"
        }
        "clock" | "clock.fill" => "<circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"M12 7v5l3 2\"/>",
        "drop" | "drop.fill" => "<path d=\"M12 2.69 5.66 9.03a9 9 0 1 0 12.68 0Z\"/>",
        "leaf" | "leaf.fill" => {
            "<path d=\"M11 20A7 7 0 0 1 9.8 6.1C15.5 5 17 4.48 19 2c1 2 2 4.18 2 8 0 5.5-4.78 10-10 10Z\"/><path d=\"M2 21c0-3 1.85-5.36 5.08-6C9.5 14.52 12 13 13 12\"/>"
        }
        "heart" | "heart.fill" => {
            "<path d=\"M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z\"/>"
        }
        "star" | "star.fill" => {
            "<path d=\"m12 2 3.09 6.26L22 9.27l-5 4.87 1.18 6.88L12 17.77l-6.18 3.25L7 14.14 2 9.27l6.91-1.01L12 2Z\"/>"
        }
        "seal" | "seal.fill" => {
            // Scalloped wax seal with a check mark (stamp / 落印).
            "<path d=\"M12 3 L13.92 4.85 L16.5 4.21 L17.23 6.77 L19.79 7.5 L19.15 10.08 L21 12 L19.15 13.92 L19.79 16.5 L17.23 17.23 L16.5 19.79 L13.92 19.15 L12 21 L10.08 19.15 L7.5 19.79 L6.77 17.23 L4.21 16.5 L4.85 13.92 L3 12 L4.85 10.08 L4.21 7.5 L6.77 6.77 L7.5 4.21 L10.08 4.85 Z\"/><path d=\"m8.8 12.2 2.2 2.2 4.2-4.4\"/>"
        }
        "book" | "book.fill" => {
            "<path d=\"M4 19.5A2.5 2.5 0 0 1 6.5 17H20\"/><path d=\"M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2Z\"/>"
        }
        "moon" | "moon.fill" => "<path d=\"M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z\"/>",
        "sun.max" | "sun.max.fill" => {
            "<circle cx=\"12\" cy=\"12\" r=\"4\"/><path d=\"M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41\"/>"
        }
        "sparkles" | "wand.and.stars" => {
            "<path d=\"m12 3 1.9 5.8L20 11l-6.1 2.2L12 19l-1.9-5.8L4 11l6.1-2.2Z\"/>"
        }
        "tray" | "tray.fill" | "folder" | "folder.fill" => {
            "<path d=\"M4 7h16v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2Z\"/><path d=\"M4 7l2-3h12l2 3\"/>"
        }
        "printer" => {
            "<path d=\"M6 9V2h12v7M6 18H4a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2h-2\"/><rect x=\"6\" y=\"14\" width=\"12\" height=\"8\"/>"
        }
        "download" => {
            "<path d=\"M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M7 10l5 5 5-5M12 15V3\"/>"
        }
        "info" => {
            "<circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"M12 16v-4M12 8h.01\"/>"
        }
        _ => {
            "<rect x=\"4\" y=\"4\" width=\"16\" height=\"16\" rx=\"4\"/><path d=\"M9 12h6M12 9v6\"/>"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::render_icon_svg;

    #[test]
    fn seal_icon_renders_distinct_from_generic_fallback() {
        let seal = render_icon_svg("seal.fill", "holm-icon");
        assert!(seal.contains("M12 3 L13.92 4.85"));
        assert!(seal.contains("m8.8 12.2 2.2 2.2 4.2-4.4"));
        // Must not be the generic placeholder (rounded rect + plus).
        assert!(!seal.contains("M9 12h6M12 9v6"));

        let outline = render_icon_svg("seal", "holm-icon");
        assert_eq!(outline, seal);
    }

    #[test]
    fn unknown_icon_still_uses_generic_fallback() {
        let svg = render_icon_svg("not-a-real-icon", "holm-icon");
        assert!(svg.contains("M9 12h6M12 9v6"));
    }
}
