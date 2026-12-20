import SwiftUI
#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// Day-1 escape hatch displaying full exported island JSON (`revisions` + `records`) with copy & share.
public struct JsonExportSheet: View {
    public let islandName: String
    public let jsonContent: String
    public let onDismiss: () -> Void

    @State private var copied: Bool = false

    public init(islandName: String, jsonContent: String, onDismiss: @escaping () -> Void) {
        self.islandName = islandName
        self.jsonContent = jsonContent
        self.onDismiss = onDismiss
    }

    public var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Button {
                        copyToClipboard(jsonContent)
                        copied = true
                    } label: {
                        Label(copied ? "已复制" : "复制 JSON", systemImage: copied ? "checkmark" : "doc.on.doc")
                    }
                    .buttonStyle(.borderedProminent)

                    ShareLink(
                        item: jsonContent,
                        subject: Text("\(islandName) 数据导出"),
                        message: Text("Holm 全量岛屿 JSON 备份")
                    ) {
                        Label("系统分享 / 存储", systemImage: "square.and.arrow.up")
                    }
                    .buttonStyle(.bordered)

                    Spacer()
                }

                ScrollView {
                    Text(jsonContent)
                        .font(.system(.caption, design: .monospaced))
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(12)
                }
                .background(.quaternary.opacity(0.4), in: RoundedRectangle(cornerRadius: 10))
            }
            .padding(16)
            .navigationTitle("\(islandName) · JSON 导出")
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("完成", action: onDismiss)
                }
            }
        }
    }

    private func copyToClipboard(_ text: String) {
        #if os(macOS)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        #else
        UIPasteboard.general.string = text
        #endif
    }
}
