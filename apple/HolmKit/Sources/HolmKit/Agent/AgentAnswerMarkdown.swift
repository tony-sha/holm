import Foundation

/// Renders the small Markdown subset the agent emits in answers into an
/// `AttributedString` **without** losing the original line structure.
///
/// `AttributedString(markdown:)` is unsuitable here: it collapses every newline
/// into a single paragraph and drops `- `/`* ` list markers, so the multi-section
/// long answers (Item 77) lose their spacing and bullets. This parser keeps each
/// `\n`, converts a leading list marker into a bullet glyph, and turns
/// `**bold**` (and `*italic*`) into presentation intent. Any asterisk that is not
/// part of a recognised run is consumed as a marker, so raw `**` can never be
/// shown to the user.
enum AgentAnswerMarkdown {
    /// Build the attributed representation of `raw`, preserving line breaks.
    static func attributed(_ raw: String) -> AttributedString {
        let normalized = raw.replacingOccurrences(of: "\r\n", with: "\n")
        let lines = normalized.components(separatedBy: "\n")

        var result = AttributedString()
        for (index, line) in lines.enumerated() {
            if index > 0 {
                result.append(AttributedString("\n"))
            }
            if let header = headerLine(line) {
                // ATX headings ("## 标题") render as a bold line with the hashes
                // consumed, so no "#" marker is ever shown raw.
                var headerAttr = inlineAttributed(header.content)
                headerAttr.inlinePresentationIntent = .stronglyEmphasized
                result.append(headerAttr)
            } else {
                result.append(inlineAttributed(line))
            }
        }
        return result
    }

    /// Plain-text projection with every Markdown marker removed. Useful for
    /// accessibility / tests that assert no raw markup survives.
    static func plainText(_ raw: String) -> String {
        String(attributed(raw).characters)
    }

    // MARK: - Block parsing

    /// Matches an ATX heading line: 1–6 leading `#` followed by a space/tab or
    /// end of line. Returns the heading level and the trimmed inner text.
    /// Returns `nil` for non-heading lines (e.g. `C#` or `#tag` without space).
    private static func headerLine(_ line: String) -> (level: Int, content: String)? {
        guard line.first == "#" else { return nil }
        var index = line.startIndex
        var hashes = 0
        while index < line.endIndex, line[index] == "#", hashes < 6 {
            hashes += 1
            index = line.index(after: index)
        }
        guard hashes >= 1 else { return nil }
        if index < line.endIndex {
            let separator = line[index]
            guard separator == " " || separator == "\t" else { return nil }
        }
        var content = String(line[index...])
        if content.first == " " || content.first == "\t" {
            content = String(content.dropFirst())
        }
        // Drop an optional CommonMark closing run of hashes ("标题 ##").
        content = content.trimmingCharacters(in: .whitespaces)
        if let hashRange = content.range(of: #"[ \t]+#{1,6}$"#, options: .regularExpression) {
            content = String(content[..<hashRange.lowerBound]).trimmingCharacters(in: .whitespaces)
        }
        return (hashes, content)
    }

    // MARK: - Inline parsing

    private static func inlineAttributed(_ line: String) -> AttributedString {
        var chars = Array(line)

        // Normalise a leading list marker ("- ", "* ", "+ ") to a bullet glyph.
        // A bold header such as "**标题**" does not match because char[1] is "*".
        if chars.count >= 2,
           (chars[0] == "-" || chars[0] == "*" || chars[0] == "+"),
           chars[1] == " " || chars[1] == "\t" {
            chars.replaceSubrange(0..<2, with: Array("• "))
        }

        var result = AttributedString()
        var buffer = ""
        var bold = false
        var italic = false

        func flush() {
            guard !buffer.isEmpty else { return }
            var segment = AttributedString(buffer)
            var intent: InlinePresentationIntent = []
            if bold { intent.insert(.stronglyEmphasized) }
            if italic { intent.insert(.emphasized) }
            if !intent.isEmpty {
                segment.inlinePresentationIntent = intent
            }
            result.append(segment)
            buffer = ""
        }

        var index = 0
        while index < chars.count {
            let char = chars[index]
            if char == "`" {
                // Inline code span ("`code`"): consume the wrapping backticks
                // and keep the inner text literal so its `*`/`#` are not
                // parsed as markup. An unmatched backtick is consumed too, so
                // a raw marker can never reach the rendered answer.
                flush()
                if let close = chars[(index + 1)...].firstIndex(of: "`") {
                    var codeSegment = AttributedString(String(chars[index + 1..<close]))
                    codeSegment.inlinePresentationIntent = .code
                    result.append(codeSegment)
                    index = close + 1
                } else {
                    index += 1
                }
            } else if char == "*" {
                if index + 1 < chars.count, chars[index + 1] == "*" {
                    // `**` toggles bold.
                    flush()
                    bold.toggle()
                    index += 2
                } else {
                    // A lone `*` toggles italic. Either way the marker itself
                    // is consumed, so no asterisk leaks into the rendered text.
                    flush()
                    italic.toggle()
                    index += 1
                }
            } else {
                buffer.append(char)
                index += 1
            }
        }
        flush()

        return result
    }
}
