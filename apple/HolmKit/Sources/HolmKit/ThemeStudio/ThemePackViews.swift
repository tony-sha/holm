import SwiftUI

#if os(macOS)
import AppKit
#elseif os(iOS)
import UIKit
#endif

/// Pure Swift mirror of `holm.theme-pack/v1` palette slots for live swatch previews
/// and local contrast feedback (authoritative validation always runs in Rust).
public struct ThemePackModePreview: Codable, Sendable, Equatable {
    public let bgSurface: String
    public let bgCard: String
    public let textPrimary: String
    public let textSecondary: String
    public let accent: String
    public let accentFg: String

    enum CodingKeys: String, CodingKey {
        case bgSurface = "bg_surface"
        case bgCard = "bg_card"
        case textPrimary = "text_primary"
        case textSecondary = "text_secondary"
        case accent
        case accentFg = "accent_fg"
    }

    public init(
        bgSurface: String,
        bgCard: String,
        textPrimary: String,
        textSecondary: String,
        accent: String,
        accentFg: String
    ) {
        self.bgSurface = bgSurface
        self.bgCard = bgCard
        self.textPrimary = textPrimary
        self.textSecondary = textSecondary
        self.accent = accent
        self.accentFg = accentFg
    }
}

public struct ThemePackPalettePreview: Codable, Sendable, Equatable {
    public let light: ThemePackModePreview
    public let dark: ThemePackModePreview

    public init(light: ThemePackModePreview, dark: ThemePackModePreview) {
        self.light = light
        self.dark = dark
    }
}

public struct ThemePackPayloadPreview: Codable, Sendable, Equatable {
    public let schemaVersion: String
    public let packId: String
    public let name: String
    public let nameEn: String
    public let author: String
    public let palette: ThemePackPalettePreview

    enum CodingKeys: String, CodingKey {
        case schemaVersion = "schema_version"
        case packId = "pack_id"
        case name
        case nameEn = "name_en"
        case author
        case palette
    }

    public static func decode(from rawJson: String) -> ThemePackPayloadPreview? {
        guard let data = rawJson.data(using: .utf8) else { return nil }
        return try? JSONDecoder().decode(ThemePackPayloadPreview.self, from: data)
    }

    /// Formats measured WCAG contrast violations into concise human-readable messages.
    public func localContrastWarnings(isEnglish: Bool) -> [String] {
        var warnings: [String] = []
        let modes: [(String, ThemePackModePreview)] = [
            (isEnglish ? "Light" : "浅色", palette.light),
            (isEnglish ? "Dark" : "深色", palette.dark),
        ]
        for (modeLabel, mode) in modes {
            let pairs: [(String, String, String)] = [
                (isEnglish ? "Primary text / card" : "主文字与卡片", mode.textPrimary, mode.bgCard),
                (isEnglish ? "Primary text / surface" : "主文字与背景", mode.textPrimary, mode.bgSurface),
                (isEnglish ? "Secondary text / card" : "次文字与卡片", mode.textSecondary, mode.bgCard),
                (isEnglish ? "Accent label / accent" : "强调按钮文字", mode.accentFg, mode.accent),
            ]
            for (pairLabel, fg, bg) in pairs {
                let ratio = HolmRGB.contrastRatio(HolmRGB(hex: fg), HolmRGB(hex: bg))
                if ratio < 4.5 {
                    let ratioText = String(format: "%.2f:1", ratio)
                    warnings.append(
                        isEnglish
                            ? "\(modeLabel) · \(pairLabel) contrast is \(ratioText) (minimum 4.5:1)"
                            : "\(modeLabel)模式 · \(pairLabel) 对比度仅 \(ratioText)（需 ≥ 4.5:1）"
                    )
                }
            }
        }
        return warnings
    }
}

/// Pure local community theme pack management sheet (import / export / apply / delete).
///
/// Strictly validates via Rust (`validateThemePackJson`) and persists only inside the
/// local-only `theme_packs` SQLite table (zero cloud sync / zero oplog writes).
public struct ThemePackLibraryView: View {
    public let listPacks: @Sendable () async throws -> [StoredThemePackRecord]
    public let validatePack: @Sendable (String) async throws -> ThemePackValidationResult
    public let importPack: @Sendable (_ rawJson: String, _ nowMs: Int64) async throws -> StoredThemePackRecord
    public let deletePack: @Sendable (_ packId: String) async throws -> Bool
    public let applyPack: @Sendable (_ packId: String) async throws -> Void
    public let clearAppliedPack: (@Sendable () async throws -> Void)?
    public let onDismiss: (() -> Void)?

    @State private var packs: [StoredThemePackRecord] = []
    @State private var isLoading: Bool = true
    @State private var importJsonDraft: String = ""
    @State private var showImportSheet: Bool = false
    @State private var validationErrors: [String] = []
    @State private var statusBanner: String?
    @State private var errorMessage: String?
    @State private var pendingDeletePack: StoredThemePackRecord?
    @State private var exportedJsonPreview: String?
    @State private var isWorking: Bool = false

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(
        listPacks: @escaping @Sendable () async throws -> [StoredThemePackRecord],
        validatePack: @escaping @Sendable (String) async throws -> ThemePackValidationResult,
        importPack: @escaping @Sendable (_ rawJson: String, _ nowMs: Int64) async throws -> StoredThemePackRecord,
        deletePack: @escaping @Sendable (_ packId: String) async throws -> Bool,
        applyPack: @escaping @Sendable (_ packId: String) async throws -> Void,
        clearAppliedPack: (@Sendable () async throws -> Void)? = nil,
        onDismiss: (() -> Void)? = nil
    ) {
        self.listPacks = listPacks
        self.validatePack = validatePack
        self.importPack = importPack
        self.deletePack = deletePack
        self.applyPack = applyPack
        self.clearAppliedPack = clearAppliedPack
        self.onDismiss = onDismiss
    }

    private var isEnglish: Bool { HolmKitL10n.isEnglish() }

    public var body: some View {
        NavigationStack {
            Group {
                if isLoading {
                    ProgressView(isEnglish ? "Loading theme packs..." : "正在加载主题包...")
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    List {
                        if let statusBanner {
                            Section {
                                Label(statusBanner, systemImage: "checkmark.circle.fill")
                                    .foregroundStyle(.green)
                                    .font(.subheadline)
                            }
                        }

                        if let errorMessage {
                            Section {
                                Label(errorMessage, systemImage: "exclamationmark.triangle.fill")
                                    .foregroundStyle(.orange)
                                    .font(.subheadline)
                            }
                        }

                        Section {
                            if packs.isEmpty {
                                ContentUnavailableView(
                                    isEnglish ? "No theme packs yet" : "还没有导入主题包",
                                    systemImage: "swatchpalette",
                                    description: Text(
                                        isEnglish
                                            ? "Import a safe JSON theme pack to customize light & dark palettes."
                                            : "点击右上角导入主题包，所有配色都会经过可读对比度校验。"
                                    )
                                )
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 12)
                            } else {
                                ForEach(packs) { pack in
                                    themePackRow(pack)
                                }
                            }
                        } header: {
                            Text(isEnglish ? "Local Theme Library" : "本地主题包库")
                        } footer: {
                            Text(
                                isEnglish
                                    ? "Theme packs are stored strictly on this device and never contain scripts or external links."
                                    : "主题包仅保存在本机，不支持脚本或外部链接，并强制要求浅深双模式对比度 ≥ 4.5:1。"
                            )
                        }

                        if let clearAppliedPack {
                            Section {
                                Button {
                                    Task {
                                        await runAction {
                                            try await clearAppliedPack()
                                            statusBanner = isEnglish
                                                ? "Restored built-in colors"
                                                : "已恢复内置主题配色"
                                        }
                                    }
                                } label: {
                                    Label(
                                        isEnglish ? "Restore built-in colors" : "恢复内置主题配色",
                                        systemImage: "arrow.counterclockwise"
                                    )
                                }
                                .disabled(isWorking)
                            }
                        }
                    }
                }
            }
            .navigationTitle(isEnglish ? "Theme Packs" : "主题包")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                if let onDismiss {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(isEnglish ? "Done" : "完成") {
                            onDismiss()
                        }
                    }
                }
                ToolbarItem(placement: .primaryAction) {
                    Button {
                        importJsonDraft = ""
                        validationErrors = []
                        showImportSheet = true
                    } label: {
                        Label(isEnglish ? "Import" : "导入", systemImage: "square.and.arrow.down")
                    }
                }
            }
            .task {
                await reload()
            }
            .sheet(isPresented: $showImportSheet) {
                importSheet
            }
            .sheet(isPresented: Binding(
                get: { exportedJsonPreview != nil },
                set: { if !$0 { exportedJsonPreview = nil } }
            )) {
                exportPreviewSheet
            }
            .confirmationDialog(
                isEnglish ? "Delete this theme pack?" : "确认删除该主题包？",
                isPresented: Binding(
                    get: { pendingDeletePack != nil },
                    set: { if !$0 { pendingDeletePack = nil } }
                ),
                titleVisibility: .visible,
                presenting: pendingDeletePack
            ) { pack in
                Button(isEnglish ? "Delete" : "删除", role: .destructive) {
                    Task {
                        await runAction {
                            _ = try await deletePack(pack.packId)
                            await reload()
                            statusBanner = isEnglish ? "Deleted theme pack" : "已删除主题包"
                        }
                    }
                }
                Button(isEnglish ? "Cancel" : "取消", role: .cancel) {
                    pendingDeletePack = nil
                }
            } message: { pack in
                let displayName = isEnglish ? pack.nameEn : pack.name
                Text(
                    isEnglish
                        ? "\"\(displayName)\" will be removed from your local library."
                        : "将从本机主题库移除「\(displayName)」。"
                )
            }
        }
        #if os(macOS)
        .frame(minWidth: 500, idealWidth: 580, minHeight: 460, idealHeight: 540)
        #endif
    }

    private func themePackRow(_ pack: StoredThemePackRecord) -> some View {
        let preview = ThemePackPayloadPreview.decode(from: pack.packJson)
        let displayName = isEnglish ? pack.nameEn : pack.name
        return VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .center, spacing: 12) {
                if let preview {
                    dualModeSwatch(preview.palette)
                }
                VStack(alignment: .leading, spacing: 2) {
                    Text(displayName)
                        .font(.headline)
                    Text(isEnglish ? "By \(pack.author)" : "作者：\(pack.author)")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Spacer()
            }

            HStack(spacing: 10) {
                Button(isEnglish ? "Apply" : "应用到当前小岛") {
                    Task {
                        await runAction {
                            try await applyPack(pack.packId)
                            statusBanner = isEnglish
                                ? "Applied \"\(displayName)\""
                                : "已应用主题包「\(displayName)」"
                        }
                    }
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
                .disabled(isWorking)

                Button(isEnglish ? "Export" : "导出") {
                    copyToClipboard(pack.packJson)
                    exportedJsonPreview = pack.packJson
                    statusBanner = isEnglish ? "Copied theme pack" : "已复制主题包内容"
                }
                .buttonStyle(.bordered)
                .controlSize(.small)

                Spacer()

                Button(role: .destructive) {
                    pendingDeletePack = pack
                } label: {
                    Image(systemName: "trash")
                }
                .buttonStyle(.borderless)
                .accessibilityLabel(isEnglish ? "Delete \(displayName)" : "删除\(displayName)")
            }
        }
        .padding(.vertical, 6)
    }

    private func dualModeSwatch(_ palette: ThemePackPalettePreview) -> some View {
        HStack(spacing: 2) {
            swatchHalf(palette.light)
            swatchHalf(palette.dark)
        }
        .frame(width: 52, height: 32)
        .clipShape(RoundedRectangle(cornerRadius: 8))
        .overlay(
            RoundedRectangle(cornerRadius: 8)
                .stroke(Color.secondary.opacity(0.25), lineWidth: 1)
        )
    }

    private func swatchHalf(_ mode: ThemePackModePreview) -> some View {
        ZStack(alignment: .bottomTrailing) {
            HolmRGB(hex: mode.bgSurface).color
            Circle()
                .fill(HolmRGB(hex: mode.accent).color)
                .frame(width: 10, height: 10)
                .padding(4)
        }
    }

    private var importSheet: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: 12) {
                Text(
                    isEnglish
                        ? "Paste a theme pack JSON (light & dark contrast must each be at least 4.5:1)."
                        : "粘贴主题包内容（浅色与深色模式各组文字对比度需 ≥ 4.5:1，不支持脚本或外链）。"
                )
                .font(.caption)
                .foregroundStyle(.secondary)

                TextEditor(text: $importJsonDraft)
                    .font(.system(.body, design: .monospaced))
                    .frame(minHeight: 180)
                    .padding(6)
                    .background(Color.secondary.opacity(0.08), in: RoundedRectangle(cornerRadius: 10))

                if !validationErrors.isEmpty {
                    VStack(alignment: .leading, spacing: 6) {
                        Label(
                            isEnglish ? "Validation issues" : "未通过安全或对比度校验",
                            systemImage: "exclamationmark.triangle.fill"
                        )
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.red)
                        ForEach(Array(validationErrors.enumerated()), id: \.offset) { _, msg in
                            Text("• \(msg)")
                                .font(.caption)
                                .foregroundStyle(.primary)
                        }
                    }
                    .padding(10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(Color.red.opacity(0.1), in: RoundedRectangle(cornerRadius: 10))
                    .transition(reduceMotion ? .opacity : .move(edge: .bottom).combined(with: .opacity))
                }

                Spacer()
            }
            .padding(20)
            .navigationTitle(isEnglish ? "Import theme pack" : "导入主题包")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(isEnglish ? "Cancel" : "取消") {
                        showImportSheet = false
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(isEnglish ? "Validate & Import" : "校验并导入") {
                        Task {
                            await validateAndImport()
                        }
                    }
                    .disabled(isWorking || importJsonDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 460, minHeight: 380)
        #endif
    }

    private var exportPreviewSheet: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: 12) {
                Text(
                    isEnglish
                        ? "Copied to clipboard. Share this safe color pack anywhere."
                        : "已复制到剪贴板，你可以直接分享这份纯色值主题包。"
                )
                .font(.caption)
                .foregroundStyle(.secondary)

                ScrollView {
                    Text(exportedJsonPreview ?? "")
                        .font(.system(.caption, design: .monospaced))
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .textSelection(.enabled)
                        .padding(12)
                }
                .background(Color.secondary.opacity(0.08), in: RoundedRectangle(cornerRadius: 10))
            }
            .padding(20)
            .navigationTitle(isEnglish ? "Export theme pack" : "导出主题包")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(isEnglish ? "Done" : "完成") {
                        exportedJsonPreview = nil
                    }
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 440, minHeight: 320)
        #endif
    }

    private func reload() async {
        isLoading = true
        errorMessage = nil
        do {
            packs = try await listPacks()
        } catch {
            errorMessage = error.localizedDescription
        }
        isLoading = false
    }

    private func validateAndImport() async {
        let raw = importJsonDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !raw.isEmpty, !isWorking else { return }
        isWorking = true
        validationErrors = []
        errorMessage = nil
        defer { isWorking = false }

        do {
            let check = try await validatePack(raw)
            guard check.valid else {
                let localWarnings = ThemePackPayloadPreview.decode(from: raw)?
                    .localContrastWarnings(isEnglish: isEnglish) ?? []
                let friendlyRustErrors = check.errorDetails.map { humanizeThemePackError($0, isEnglish: isEnglish) }
                validationErrors = localWarnings.isEmpty ? friendlyRustErrors : localWarnings
                return
            }
            let nowMs = Int64(Date().timeIntervalSince1970 * 1000.0)
            let saved = try await importPack(raw, nowMs)
            await reload()
            let displayName = isEnglish ? saved.nameEn : saved.name
            statusBanner = isEnglish
                ? "Imported \"\(displayName)\""
                : "已导入主题包「\(displayName)」"
            showImportSheet = false
        } catch {
            validationErrors = [humanizeThemePackError(error.localizedDescription, isEnglish: isEnglish)]
        }
    }

    private func runAction(_ work: () async throws -> Void) async {
        guard !isWorking else { return }
        isWorking = true
        errorMessage = nil
        defer { isWorking = false }
        do {
            try await work()
        } catch {
            errorMessage = humanizeThemePackError(error.localizedDescription, isEnglish: isEnglish)
        }
    }

    private func copyToClipboard(_ text: String) {
        #if os(macOS)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        #elseif os(iOS)
        UIPasteboard.general.string = text
        #endif
    }
}

/// Converts low-level Rust theme pack errors into clear, jargon-free user messages
/// while preserving measured WCAG contrast ratios (e.g., `3.10:1`).
public func humanizeThemePackError(_ raw: String, isEnglish: Bool) -> String {
    let lower = raw.lowercased()
    if lower.contains("unknown field") || lower.contains("invalid theme pack json") {
        return isEnglish
            ? "Contains unsupported fields or invalid format. Only standard color slots are allowed."
            : "包含不支持的字段或格式错误，主题包仅允许标准色值字段。"
    }
    if lower.contains("invalid hex color") {
        return isEnglish
            ? "Every color must use strict #RRGGBB format. Links and styles are blocked."
            : "所有颜色必须使用 #RRGGBB 格式，已拦截外部链接或样式注入。"
    }
    if lower.contains("too large") || lower.contains("maximum size") {
        return isEnglish
            ? "Theme pack file is too large (maximum 16 KB)."
            : "主题包体积超出上限（最多 16 KB）。"
    }
    if lower.contains("contrast ratio") {
        return isEnglish
            ? "Contrast check failed: \(raw)"
            : "对比度未达标（需 ≥ 4.5:1）：\(raw)"
    }
    return raw
}
