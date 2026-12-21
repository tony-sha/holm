import Foundation
import Testing
@testable import HolmKit

@Suite("Global Hotkey")
struct GlobalHotkeyManagerTests {
    @Test("Recommended preset does not conflict with app shortcuts")
    func recommendedPresetNoConflict() {
        #expect(!HotkeyShortcut.recommended.conflictsWithAppShortcuts)
        for preset in HotkeyShortcut.presets {
            #expect(!preset.conflictsWithAppShortcuts)
        }
    }

    @Test("App reserved shortcuts are flagged as conflicts")
    func detectsReservedAppShortcuts() {
        let cmdK = HotkeyShortcut(keyCode: HotkeyShortcut.keyCodeK, carbonModifiers: HotkeyShortcut.cmdKeyMask, displayString: "⌘K")
        let cmdJ = HotkeyShortcut(keyCode: HotkeyShortcut.keyCodeJ, carbonModifiers: HotkeyShortcut.cmdKeyMask, displayString: "⌘J")
        let shiftCmdN = HotkeyShortcut(
            keyCode: HotkeyShortcut.keyCodeN,
            carbonModifiers: HotkeyShortcut.cmdKeyMask | HotkeyShortcut.shiftKeyMask,
            displayString: "⇧⌘N"
        )
        let shiftCmdT = HotkeyShortcut(
            keyCode: HotkeyShortcut.keyCodeT,
            carbonModifiers: HotkeyShortcut.cmdKeyMask | HotkeyShortcut.shiftKeyMask,
            displayString: "⇧⌘T"
        )
        let shiftCmdY = HotkeyShortcut(
            keyCode: HotkeyShortcut.keyCodeY,
            carbonModifiers: HotkeyShortcut.cmdKeyMask | HotkeyShortcut.shiftKeyMask,
            displayString: "⇧⌘Y"
        )
        #expect(cmdK.conflictsWithAppShortcuts)
        #expect(cmdJ.conflictsWithAppShortcuts)
        #expect(shiftCmdN.conflictsWithAppShortcuts)
        #expect(shiftCmdT.conflictsWithAppShortcuts)
        #expect(shiftCmdY.conflictsWithAppShortcuts)
    }

    @Test("eventHotKeyExistsErr maps to plain-language conflict text")
    func mapsExistingHotKeyError() {
        let msg = HotkeyShortcut.friendlyErrorMessage(for: -9878)
        #expect(msg.contains("占用"))
        #expect(!msg.contains("-9878"))
    }

    #if os(macOS)
    @Test("GlobalHotkeyManager defaults strictly OFF and suspends cleanly")
    @MainActor
    func managerDefaultsOffAndSuspends() {
        let suiteName = "holm.hotkey.test.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let manager = GlobalHotkeyManager(defaults: defaults) {}
        #expect(!manager.isEnabled)
        #expect(!manager.isRegistered)
        #expect(manager.shortcut == .recommended)

        manager.isTemporarilySuspended = true
        #expect(!manager.isRegistered)

        manager.clearShortcut()
        #expect(!manager.isEnabled)
        #expect(manager.shortcut == nil)
        #expect(manager.lastErrorMessage == nil)

        manager.resetToRecommended()
        #expect(manager.shortcut == .recommended)
        manager.unregisterAll()
    }
    #endif
}
