import HolmKit
import SwiftUI

/// Settings container presenting the three-layer `ModelHubSettingsView` alongside
/// macOS Desktop & Menu Bar configuration in a native `TabView`.
public struct ByokSettingsView: View {
    @Bindable public var appModel: HolmAppModel

    public init(appModel: HolmAppModel) {
        self.appModel = appModel
    }

    public var body: some View {
        #if os(macOS)
        TabView {
            ModelHubSettingsView(store: appModel.modelHub)
                .tabItem {
                    Label(appModel.appLanguage.isEnglish() ? "Models" : "模型与渠道", systemImage: "cpu")
                }

            DesktopMenuBarSettingsTab(appModel: appModel)
                .tabItem {
                    Label(appModel.appLanguage.isEnglish() ? "Desktop & Menu Bar" : "桌面与菜单栏", systemImage: "menubar.rectangle")
                }
        }
        #else
        TabView {
            ModelHubSettingsView(store: appModel.modelHub)
                .tabItem {
                    Label(appModel.appLanguage.isEnglish() ? "Models" : "模型与渠道", systemImage: "cpu")
                }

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
            }
            .tabItem {
                Label(appModel.appLanguage.isEnglish() ? "General" : "通用", systemImage: "globe")
            }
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
