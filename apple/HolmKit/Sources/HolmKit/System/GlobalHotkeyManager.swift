import Foundation

/// Value representation of a configurable global hotkey.
/// Available on all platforms for preference encoding and unit tests; Carbon registration runs on macOS only.
public struct HotkeyShortcut: Codable, Sendable, Equatable, Hashable, Identifiable {
    public var id: String { "\(carbonModifiers):\(keyCode)" }

    public let keyCode: UInt32
    public let carbonModifiers: UInt32
    public let displayString: String

    public init(keyCode: UInt32, carbonModifiers: UInt32, displayString: String) {
        self.keyCode = keyCode
        self.carbonModifiers = carbonModifiers
        self.displayString = displayString
    }

    // Carbon modifier & virtual key constants duplicated as literals so the value type stays platform-neutral.
    public static let cmdKeyMask: UInt32 = 256
    public static let shiftKeyMask: UInt32 = 512
    public static let optionKeyMask: UInt32 = 2048
    public static let controlKeyMask: UInt32 = 4096

    public static let keyCodeSpace: UInt32 = 49
    public static let keyCodeH: UInt32 = 4
    public static let keyCodeJ: UInt32 = 38
    public static let keyCodeK: UInt32 = 40
    public static let keyCodeN: UInt32 = 45
    public static let keyCodeT: UInt32 = 17
    public static let keyCodeY: UInt32 = 16
    public static let keyCodeL: UInt32 = 37

    /// Recommended default preset when a user opts in (`⌃⌥Space`). Zero conflict with app shortcuts.
    public static let recommended = HotkeyShortcut(
        keyCode: keyCodeSpace,
        carbonModifiers: controlKeyMask | optionKeyMask,
        displayString: "⌃⌥Space"
    )

    public static let presets: [HotkeyShortcut] = [
        .recommended,
        HotkeyShortcut(
            keyCode: keyCodeH,
            carbonModifiers: controlKeyMask | optionKeyMask,
            displayString: "⌃⌥H"
        ),
        HotkeyShortcut(
            keyCode: keyCodeL,
            carbonModifiers: controlKeyMask | optionKeyMask,
            displayString: "⌃⌥L"
        ),
    ]

    /// App shortcuts bound in `HolmApp.swift` (`⌘K`, `⌘J`, `⇧⌘N`, `⇧⌘T`, `⇧⌘Y`).
    public var conflictsWithAppShortcuts: Bool {
        let reserved: [(UInt32, UInt32)] = [
            (Self.keyCodeK, Self.cmdKeyMask),
            (Self.keyCodeJ, Self.cmdKeyMask),
            (Self.keyCodeN, Self.cmdKeyMask | Self.shiftKeyMask),
            (Self.keyCodeT, Self.cmdKeyMask | Self.shiftKeyMask),
            (Self.keyCodeY, Self.cmdKeyMask | Self.shiftKeyMask),
        ]
        return reserved.contains { $0.0 == keyCode && $0.1 == carbonModifiers }
    }

    /// Plain-language error message mapping Carbon `eventHotKeyExistsErr` (`-9878`) and others.
    public static func friendlyErrorMessage(for osStatus: Int32) -> String {
        if osStatus == -9878 {
            return "该快捷键已被其他应用占用，请换一个组合或点击清除。"
        }
        return "暂时无法启用全局快捷键，请尝试其他组合。"
    }
}

#if os(macOS)
import Carbon.HIToolbox
import Observation

/// Holds raw Carbon handles so `deinit` can tear them down cleanly under Swift 6 strict concurrency.
private final class CarbonHotkeyHandles: @unchecked Sendable {
    var hotKeyRef: EventHotKeyRef?
    var eventHandlerRef: EventHandlerRef?

    func unregisterHotKey() {
        if let ref = hotKeyRef {
            UnregisterEventHotKey(ref)
            hotKeyRef = nil
        }
    }

    func removeHandler() {
        if let ref = eventHandlerRef {
            RemoveEventHandler(ref)
            eventHandlerRef = nil
        }
    }

    deinit {
        unregisterHotKey()
        removeHandler()
    }
}

/// Trampoline context stored behind `Unmanaged.passRetained` while the Carbon event handler is installed.
private final class HotkeyCallbackBox: @unchecked Sendable {
    private let handler: @MainActor @Sendable () -> Void

    init(handler: @escaping @MainActor @Sendable () -> Void) {
        self.handler = handler
    }

    func fire() {
        let callback = handler
        Task { @MainActor in
            callback()
        }
    }
}

/// Carbon `RegisterEventHotKey` global hotkey manager requiring zero Accessibility permissions.
/// Strictly **disabled by default**; users opt in via Preferences.
@Observable
@MainActor
public final class GlobalHotkeyManager {
    public static let enabledDefaultsKey = "holm.macos.global_hotkey.enabled"
    public static let shortcutDefaultsKey = "holm.macos.global_hotkey.shortcut"

    private static let hotKeySignature: OSType = 0x484F_4C4D // 'HOLM'
    private static let hotKeyIdValue: UInt32 = 1

    public private(set) var isRegistered: Bool = false
    public private(set) var lastErrorMessage: String?

    /// Temporarily suspends registration while recording a shortcut or focusing raw-key input fields.
    public var isTemporarilySuspended: Bool = false {
        didSet {
            guard oldValue != isTemporarilySuspended else { return }
            applyRegistrationState()
        }
    }

    public var isEnabled: Bool {
        didSet {
            guard oldValue != isEnabled else { return }
            defaults.set(isEnabled, forKey: Self.enabledDefaultsKey)
            applyRegistrationState()
        }
    }

    public var shortcut: HotkeyShortcut? {
        didSet {
            guard oldValue != shortcut else { return }
            if let shortcut, let data = try? JSONEncoder().encode(shortcut) {
                defaults.set(data, forKey: Self.shortcutDefaultsKey)
            } else {
                defaults.removeObject(forKey: Self.shortcutDefaultsKey)
            }
            applyRegistrationState()
        }
    }

    @ObservationIgnored
    private let defaults: UserDefaults
    @ObservationIgnored
    private let onTrigger: @MainActor @Sendable () -> Void
    @ObservationIgnored
    private let handles = CarbonHotkeyHandles()
    @ObservationIgnored
    private var callbackBox: Unmanaged<HotkeyCallbackBox>?

    public init(
        defaults: UserDefaults = .standard,
        onTrigger: @escaping @MainActor @Sendable () -> Void
    ) {
        self.defaults = defaults
        self.onTrigger = onTrigger
        // Default strictly OFF unless user explicitly enabled it.
        self.isEnabled = defaults.bool(forKey: Self.enabledDefaultsKey)
        if let data = defaults.data(forKey: Self.shortcutDefaultsKey),
           let decoded = try? JSONDecoder().decode(HotkeyShortcut.self, from: data) {
            self.shortcut = decoded
        } else {
            self.shortcut = .recommended
        }
        applyRegistrationState()
    }

    public func clearShortcut() {
        isEnabled = false
        shortcut = nil
        lastErrorMessage = nil
    }

    public func resetToRecommended() {
        lastErrorMessage = nil
        shortcut = .recommended
    }

    public func unregisterAll() {
        handles.unregisterHotKey()
        handles.removeHandler()
        if let box = callbackBox {
            box.release()
            callbackBox = nil
        }
        isRegistered = false
    }

    private func applyRegistrationState() {
        handles.unregisterHotKey()
        isRegistered = false
        lastErrorMessage = nil

        guard isEnabled, !isTemporarilySuspended, let shortcut else {
            if !isEnabled {
                handles.removeHandler()
                if let box = callbackBox {
                    box.release()
                    callbackBox = nil
                }
            }
            return
        }

        if shortcut.conflictsWithAppShortcuts {
            lastErrorMessage = "该快捷键与 Holm 应用内常用快捷键冲突，请选择其他组合。"
            return
        }

        guard installEventHandlerIfNeeded() else {
            return
        }

        let hotKeyID = EventHotKeyID(signature: Self.hotKeySignature, id: Self.hotKeyIdValue)
        var hotKeyRef: EventHotKeyRef?
        let status = RegisterEventHotKey(
            shortcut.keyCode,
            shortcut.carbonModifiers,
            hotKeyID,
            GetApplicationEventTarget(),
            0,
            &hotKeyRef
        )
        if status == noErr, let hotKeyRef {
            handles.hotKeyRef = hotKeyRef
            isRegistered = true
        } else {
            handles.removeHandler()
            if let box = callbackBox {
                box.release()
                callbackBox = nil
            }
            lastErrorMessage = HotkeyShortcut.friendlyErrorMessage(for: status)
        }
    }

    private func installEventHandlerIfNeeded() -> Bool {
        if handles.eventHandlerRef != nil {
            return true
        }
        var eventSpec = EventTypeSpec(
            eventClass: OSType(kEventClassKeyboard),
            eventKind: UInt32(kEventHotKeyPressed)
        )
        let box = HotkeyCallbackBox(handler: onTrigger)
        let retained = Unmanaged.passRetained(box)

        let callback: EventHandlerUPP = { _, event, userData in
            guard let event, let userData else { return OSStatus(eventNotHandledErr) }
            var hotKeyID = EventHotKeyID()
            let err = GetEventParameter(
                event,
                EventParamName(kEventParamDirectObject),
                EventParamType(typeEventHotKeyID),
                nil,
                MemoryLayout<EventHotKeyID>.size,
                nil,
                &hotKeyID
            )
            guard err == noErr,
                  hotKeyID.signature == GlobalHotkeyManager.hotKeySignature,
                  hotKeyID.id == GlobalHotkeyManager.hotKeyIdValue else {
                return OSStatus(eventNotHandledErr)
            }
            let callbackBox = Unmanaged<HotkeyCallbackBox>.fromOpaque(userData).takeUnretainedValue()
            callbackBox.fire()
            return noErr
        }

        var handlerRef: EventHandlerRef?
        let status = InstallEventHandler(
            GetApplicationEventTarget(),
            callback,
            1,
            &eventSpec,
            retained.toOpaque(),
            &handlerRef
        )
        if status == noErr, let handlerRef {
            handles.eventHandlerRef = handlerRef
            callbackBox = retained
            return true
        } else {
            retained.release()
            lastErrorMessage = HotkeyShortcut.friendlyErrorMessage(for: status)
            return false
        }
    }

    deinit {
        handles.unregisterHotKey()
        handles.removeHandler()
        callbackBox?.release()
    }
}
#endif
