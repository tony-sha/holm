import Foundation
import SwiftUI

#if canImport(UIKit)
import UIKit
#elseif canImport(AppKit)
import AppKit
#endif

/// Thread-safe, `NSCache`-backed local media reader for `<baseDir>/attachments/<shard>/<sha>.<ext>`.
/// Enforces strict 64-char lowercase hex SHA-256 IDs and refuses symlinks.
public final class LocalMediaCache: @unchecked Sendable {
    public let baseDirectoryURL: URL
    private let thumbCache = NSCache<NSString, NSData>()
    private let fullCache = NSCache<NSString, NSData>()
    private let fileManager: FileManager

    public init(baseDirectoryURL: URL, fileManager: FileManager = .default) {
        self.baseDirectoryURL = baseDirectoryURL
        self.fileManager = fileManager
        thumbCache.countLimit = 160
        thumbCache.totalCostLimit = 16 * 1024 * 1024
        fullCache.countLimit = 24
        fullCache.totalCostLimit = 64 * 1024 * 1024
    }

    public func loadThumbnailData(attachmentId: String) -> Data? {
        guard SpaceShowcaseMath.isValidAttachmentId(attachmentId) else { return nil }
        let key = attachmentId as NSString
        if let cached = thumbCache.object(forKey: key) {
            return cached as Data
        }
        let shard = String(attachmentId.prefix(2))
        let rel = "attachments/\(shard)/\(attachmentId).thumb.jpg"
        if let data = readRegularNonSymlink(relativePath: rel) {
            thumbCache.setObject(data as NSData, forKey: key, cost: data.count)
            return data
        }
        // Graceful fallback to main image if no dedicated thumbnail exists.
        return loadFullImageData(attachmentId: attachmentId)
    }

    public func loadFullImageData(attachmentId: String) -> Data? {
        guard SpaceShowcaseMath.isValidAttachmentId(attachmentId) else { return nil }
        let key = attachmentId as NSString
        if let cached = fullCache.object(forKey: key) {
            return cached as Data
        }
        let shard = String(attachmentId.prefix(2))
        for ext in ["jpg", "png", "webp", "jpeg"] {
            let rel = "attachments/\(shard)/\(attachmentId).\(ext)"
            if let data = readRegularNonSymlink(relativePath: rel) {
                fullCache.setObject(data as NSData, forKey: key, cost: data.count)
                return data
            }
        }
        return nil
    }

    public func loadThumbnailImage(attachmentId: String) -> Image? {
        guard let data = loadThumbnailData(attachmentId: attachmentId) else { return nil }
        return Self.decodeImage(from: data)
    }

    public static func decodeImage(from data: Data) -> Image? {
        #if canImport(UIKit)
        guard let ui = UIImage(data: data) else { return nil }
        return Image(uiImage: ui)
        #elseif canImport(AppKit)
        guard let ns = NSImage(data: data) else { return nil }
        return Image(nsImage: ns)
        #else
        return nil
        #endif
    }

    private func readRegularNonSymlink(relativePath: String) -> Data? {
        let rootPath = baseDirectoryURL.resolvingSymlinksInPath().path
        let candidate = baseDirectoryURL.appendingPathComponent(relativePath)
        guard let attrs = try? fileManager.attributesOfItem(atPath: candidate.path),
              let fileType = attrs[.type] as? FileAttributeType,
              fileType == .typeRegular else {
            return nil
        }
        let resolvedPath = candidate.resolvingSymlinksInPath().path
        guard resolvedPath.hasPrefix(rootPath + "/") else { return nil }
        return try? Data(contentsOf: candidate, options: [.mappedIfSafe])
    }
}

/// Calm full-screen/sheet image previewer for local photos.
public struct HolmMediaLightboxView: View {
    public let title: String?
    public let dateLabel: String?
    public let imageData: Data?
    public let onDismiss: () -> Void

    public init(
        title: String? = nil,
        dateLabel: String? = nil,
        imageData: Data?,
        onDismiss: @escaping () -> Void
    ) {
        self.title = title
        self.dateLabel = dateLabel
        self.imageData = imageData
        self.onDismiss = onDismiss
    }

    public var body: some View {
        NavigationStack {
            ZStack {
                Color.black.ignoresSafeArea()
                if let imageData, let image = LocalMediaCache.decodeImage(from: imageData) {
                    image
                        .resizable()
                        .scaledToFit()
                        .padding(12)
                } else {
                    VStack(spacing: 8) {
                        Image(systemName: "photo")
                            .font(.largeTitle)
                            .foregroundStyle(.white.opacity(0.6))
                        Text(HolmKitL10n.isEnglish() ? "Photo only stored on original device" : "此照片仅保存在原设备")
                            .font(.subheadline)
                            .foregroundStyle(.white.opacity(0.75))
                    }
                }
            }
            .navigationTitle(title ?? (HolmKitL10n.isEnglish() ? "Photo" : "查看照片"))
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(HolmKitL10n.isEnglish() ? "Close" : "关闭", action: onDismiss)
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 520, minHeight: 420)
        #endif
    }
}
