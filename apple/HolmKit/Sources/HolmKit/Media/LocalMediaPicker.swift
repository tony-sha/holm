import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

#if os(macOS)
import AppKit
#endif

/// Cross-platform pure-local photo picker button supporting `PhotosPicker` (iOS 18 / macOS 15)
/// and an optional `NSOpenPanel` file chooser on macOS.
///
/// Selected images are immediately resized and stripped of EXIF/GPS metadata via
/// `LocalMediaProcessor.prepareImage(rawData:)` before being returned to the caller.
public struct HolmLocalMediaPickerButton: View {
    public let label: String
    public let onPrepared: @MainActor (PreparedLocalMedia) -> Void
    public let onError: @MainActor (String) -> Void

    @State private var selectedItem: PhotosPickerItem?
    @State private var isProcessing = false

    public init(
        label: String = "添加照片",
        onPrepared: @escaping @MainActor (PreparedLocalMedia) -> Void,
        onError: @escaping @MainActor (String) -> Void
    ) {
        self.label = label
        self.onPrepared = onPrepared
        self.onError = onError
    }

    public var body: some View {
        let buttonTitle = isProcessing
            ? (HolmKitL10n.isEnglish() ? "Processing..." : "处理中…")
            : label
        HStack(spacing: 8) {
            PhotosPicker(
                selection: $selectedItem,
                matching: .images,
                photoLibrary: .shared()
            ) {
                Label(buttonTitle, systemImage: "photo.badge.plus")
            }
            .disabled(isProcessing)
            .onChange(of: selectedItem) { _, newItem in
                guard let newItem else { return }
                Task { @MainActor in
                    isProcessing = true
                    defer {
                        isProcessing = false
                        selectedItem = nil
                    }
                    do {
                        guard let data = try await newItem.loadTransferable(type: Data.self) else {
                            throw LocalMediaError.unsupportedImageData
                        }
                        let prepared = try LocalMediaProcessor.prepareImage(rawData: data)
                        onPrepared(prepared)
                    } catch {
                        onError(error.localizedDescription)
                    }
                }
            }

            #if os(macOS)
            Button {
                pickFromFinder()
            } label: {
                Image(systemName: "folder")
            }
            .help(HolmKitL10n.isEnglish() ? "Choose local image file" : "从本地文件夹选择图片")
            .disabled(isProcessing)
            #endif
        }
    }

    #if os(macOS)
    @MainActor
    private func pickFromFinder() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.jpeg, .png, .webP, .heic]
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        panel.prompt = HolmKitL10n.isEnglish() ? "Select" : "选择"

        guard panel.runModal() == .OK, let url = panel.url else { return }
        isProcessing = true
        defer { isProcessing = false }
        do {
            let values = try url.resourceValues(forKeys: [.fileSizeKey])
            if let size = values.fileSize, size > LocalMediaProcessor.maxRawInputBytes {
                throw LocalMediaError.emptyOrTooLarge(
                    actualBytes: size,
                    maxBytes: LocalMediaProcessor.maxRawInputBytes
                )
            }
            let raw = try Data(contentsOf: url, options: [.mappedIfSafe])
            let prepared = try LocalMediaProcessor.prepareImage(rawData: raw)
            onPrepared(prepared)
        } catch {
            onError(error.localizedDescription)
        }
    }
    #endif
}
