import SwiftUI
import Testing
@testable import HolmKit

@Suite("HolmShortcutParser Parsing & Conflict Blacklist Tests")
struct HolmShortcutParserTests {
    @Test("Parses valid modifier shortcuts and auto-completes bare alphanumeric keys with Command")
    func testValidShortcutsAndBareAlphaCommandCompletion() throws {
        let cmdN = try #require(HolmShortcutParser.parse("cmd+n"))
        #expect(cmdN.key == KeyEquivalent("n"))
        #expect(cmdN.modifiers == .command)
        #expect(cmdN.displayBadge == "⌘N")

        let bareN = try #require(HolmShortcutParser.parse("n"))
        #expect(bareN == cmdN)

        let cmdEnter = try #require(HolmShortcutParser.parse("cmd+enter"))
        #expect(cmdEnter.key == .return)
        #expect(cmdEnter.modifiers == .command)
        #expect(cmdEnter.displayBadge == "⌘↵")

        let cmdReturn = try #require(HolmShortcutParser.parse("Command + Return"))
        #expect(cmdReturn == cmdEnter)

        let cmdShiftR = try #require(HolmShortcutParser.parse("cmd+shift+r"))
        #expect(cmdShiftR.key == KeyEquivalent("r"))
        #expect(cmdShiftR.modifiers == [.command, .shift])
        #expect(cmdShiftR.displayBadge == "⌘⇧R")

        let ctrlOpt1 = try #require(HolmShortcutParser.parse("ctrl+opt+1"))
        #expect(ctrlOpt1.key == KeyEquivalent("1"))
        #expect(ctrlOpt1.modifiers == [.control, .option])
        #expect(ctrlOpt1.displayBadge == "⌃⌥1")

        let cmdSpace = try #require(HolmShortcutParser.parse("cmd+space"))
        #expect(cmdSpace.key == .space)
        #expect(cmdSpace.modifiers == .command)
        #expect(cmdSpace.displayBadge == "⌘Space")
    }

    @Test("Allows bare escape only and rejects bare space/tab/delete/enter/arrows and invalid inputs")
    func testBareSpecialKeyAllowAndRejectRules() throws {
        let esc = try #require(HolmShortcutParser.parse("escape"))
        #expect(esc.key == .escape)
        #expect(esc.modifiers == [])
        #expect(esc.displayBadge == "⎋")

        let escShort = try #require(HolmShortcutParser.parse("ESC"))
        #expect(escShort == esc)

        let disallowedBareKeys = [
            nil, "", "   ",
            "space", "tab", "delete", "backspace", "enter", "return",
            "up", "down", "left", "right",
            "/", "cmd+", "+n", "cmd++n", "cmd+cmd+n", "unknown+n",
        ]
        for raw in disallowedBareKeys {
            #expect(HolmShortcutParser.parse(raw) == nil, "Expected nil for \(String(describing: raw))")
        }
    }

    @Test("Blocks macOS system and Holm global reserved shortcuts")
    func testBlacklistBlocksSystemAndHostShortcuts() {
        let blocked = [
            "cmd+q", "cmd+w", "cmd+h", "cmd+m",
            "cmd+c", "cmd+v", "cmd+x", "cmd+a",
            "cmd+z", "cmd+shift+z", "cmd+,", "cmd+tab",
            "cmd+k", "cmd+j", "cmd+shift+n", "cmd+shift+t",
            "q", "k", "j", "shift+cmd+n", "command+shift+t",
        ]
        for expr in blocked {
            #expect(HolmShortcutParser.parse(expr) == nil, "Expected blacklist to block \(expr)")
        }
    }
}
