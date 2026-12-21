import HolmKit
import SwiftUI

/// Pure Model & Provider Hub container presented from model entry points.
/// General desktop/menu-bar/language preferences live separately in `PreferencesSettingsView`.
public struct ByokSettingsView: View {
    @Bindable public var appModel: HolmAppModel

    public init(appModel: HolmAppModel) {
        self.appModel = appModel
    }

    public var body: some View {
        ModelHubSettingsView(store: appModel.modelHub)
    }
}

/// General app preferences (Language + macOS Menu Bar mini view), separated from Model Hub.
public struct PreferencesSettingsView: View {
    @Bindable public var appModel: HolmAppModel

    public init(appModel: HolmAppModel) {
        self.appModel = appModel
    }

    public var body: some View {
        #if os(macOS)
        DesktopMenuBarSettingsTab(appModel: appModel)
        #else
        NavigationStack {
            Form {
                Section(appModel.appLanguage.isEnglish() ? "Language" : "显示语言") {
                    Picker(appModel.appLanguage.isEnglish() ? "App Language" : "应用语言", selection: $appModel.appLanguage) {
                        ForEach(AppLanguage.allCases) { lang in
                            Text(lang.displayName).tag(lang)
                        }
                    }
                    Text(
                        appModel.appLanguage.isEnglish()
                            ? "Changes take effect immediately. System camera/LAN permission prompts follow iOS Settings."
                            : "切换后立即生效；系统相机/局域网权限弹窗仅跟随 iOS 系统设置。"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }

                SensoryPreferencesSection(isEnglish: appModel.appLanguage.isEnglish())
            }
            .navigationTitle(appModel.appLanguage.isEnglish() ? "Preferences" : "偏好设置")
        }
        #endif
    }
}

#if os(macOS)
private struct DesktopMenuBarSettingsTab: View {
    @Bindable var appModel: HolmAppModel
    @Environment(\.dismiss) private var dismiss

    private var pinnedIslandSelection: Binding<String> {
        Binding(
            get: { appModel.pinnedIslandId ?? "" },
            set: { newValue in
                appModel.pinnedIslandId = newValue.isEmpty ? nil : newValue
            }
        )
    }

    var body: some View {
        NavigationStack {
            Form {
                Section(appModel.appLanguage.isEnglish() ? "Language" : "显示语言") {
                    Picker(appModel.appLanguage.isEnglish() ? "App Language" : "应用语言", selection: $appModel.appLanguage) {
                        ForEach(AppLanguage.allCases) { lang in
                            Text(lang.displayName).tag(lang)
                        }
                    }
                    Text(
                        appModel.appLanguage.isEnglish()
                            ? "Changes take effect immediately across the interface, exports, and suggestions."
                            : "切换后即时作用于界面、导出与智能建议。"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }

                Section(appModel.appLanguage.isEnglish() ? "Menu Bar Mini View" : "菜单栏常驻微视图") {
                    Toggle(
                        appModel.appLanguage.isEnglish() ? "Show Holm in Menu Bar" : "在菜单栏显示 Holm 微视图",
                        isOn: $appModel.isMenuBarEnabled
                    )

                    Picker(
                        appModel.appLanguage.isEnglish() ? "Pinned Island" : "菜单栏钉选小岛",
                        selection: pinnedIslandSelection
                    ) {
                        Text(appModel.appLanguage.isEnglish() ? "Follow active window island" : "跟随当前主窗口小岛").tag("")
                        ForEach(appModel.store.islands) { island in
                            Text(
                                SeedLocalizationOverlay.localizedSummary(
                                    island,
                                    language: appModel.appLanguage
                                ).name
                            ).tag(island.islandId)
                        }
                    }
                    .disabled(!appModel.isMenuBarEnabled)
                }

                SensoryPreferencesSection(isEnglish: appModel.appLanguage.isEnglish())

                Section(appModel.appLanguage.isEnglish() ? "Global Shortcut (Optional)" : "全局快捷键（默认关闭）") {
                    Toggle(
                        appModel.appLanguage.isEnglish() ? "Enable Global Shortcut to Bring Holm Forward" : "启用全局快捷键唤起 Holm",
                        isOn: Binding(
                            get: { appModel.globalHotkey.isEnabled },
                            set: { appModel.globalHotkey.isEnabled = $0 }
                        )
                    )

                    Picker(
                        appModel.appLanguage.isEnglish() ? "Shortcut Combination" : "快捷键组合",
                        selection: Binding(
                            get: { appModel.globalHotkey.shortcut ?? .recommended },
                            set: { appModel.globalHotkey.shortcut = $0 }
                        )
                    ) {
                        ForEach(HotkeyShortcut.presets) { preset in
                            Text(preset.displayString).tag(preset)
                        }
                    }
                    .disabled(!appModel.globalHotkey.isEnabled)

                    if let errorMsg = appModel.globalHotkey.lastErrorMessage {
                        Text(errorMsg)
                            .font(.caption)
                            .foregroundStyle(DesignTokens.toneColor(.critical))
                    }

                    HStack {
                        Button(appModel.appLanguage.isEnglish() ? "Clear Shortcut" : "清除快捷键") {
                            appModel.globalHotkey.clearShortcut()
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)

                        Button(appModel.appLanguage.isEnglish() ? "Restore Recommended" : "恢复推荐 (⌃⌥Space)") {
                            appModel.globalHotkey.resetToRecommended()
                        }
                        .buttonStyle(.plain)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    }

                    Text(
                        appModel.appLanguage.isEnglish()
                            ? "No Accessibility permission required. Disabled by default so it never interferes with your system shortcuts."
                            : "无需辅助功能权限，默认关闭，避免干扰你的系统或应用快捷键。"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }

                Section {
                    Text(
                        appModel.appLanguage.isEnglish()
                            ? "You can re-enable the menu bar icon anytime via ⌘,. Closing the main window keeps Holm running in the menu bar."
                            : "关闭菜单栏图标后，可随时按 ⌘, 打开设置重新开启；关闭主窗口时 Holm 仍可在菜单栏常驻运行，并可一键唤醒主窗口。"
                    )
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            .formStyle(.grouped)
            .navigationTitle(appModel.appLanguage.isEnglish() ? "Desktop & Menu Bar" : "桌面与菜单栏")
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(appModel.appLanguage.isEnglish() ? "Done" : "完成") {
                        dismiss()
                    }
                }
            }
        }
    }
}
#endif

private struct SensoryPreferencesSection: View {
    let isEnglish: Bool
    @State private var soundEnabled: Bool = HolmSensoryEngine.shared.isSoundEnabled

    var body: some View {
        Section(isEnglish ? "Haptics & Light Sound" : "触感与轻音效") {
            Toggle(
                isEnglish ? "Enable synthesized light sound effects" : "开启轻音效反馈",
                isOn: Binding(
                    get: { soundEnabled },
                    set: { enabled in
                        soundEnabled = enabled
                        HolmSensoryEngine.shared.setSoundEnabled(enabled)
                        if enabled {
                            HolmSensoryEngine.shared.play(.tick)
                        }
                    }
                )
            )
            Text(
                isEnglish
                    ? "Off by default. Synthesized in memory with zero audio asset files; respects your silent switch."
                    : "默认关闭。纯代码实时合成，零音频文件体积，并尊重系统静音键。"
            )
            .font(.caption)
            .foregroundStyle(.secondary)
        }
    }
}
