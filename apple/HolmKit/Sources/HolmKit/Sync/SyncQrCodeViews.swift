import CoreImage
import CoreImage.CIFilterBuiltins
import Foundation
import SwiftUI

#if os(iOS)
import UIKit
import VisionKit
#endif

// MARK: - QR generation & image decoding (cross-platform)

/// Renders a pairing URI (`holm://pair/v1?k=...`) as a crisp pixel-aligned QR code using CoreImage.
public struct SyncPairingQrImageView: View {
    public let payload: String
    public let size: CGFloat

    public init(payload: String, size: CGFloat = 180) {
        self.payload = payload
        self.size = size
    }

    public var body: some View {
        Group {
            if let cgImage = Self.makeQRCodeCGImage(from: payload) {
                Image(decorative: cgImage, scale: 1.0)
                    .interpolation(.none)
                    .resizable()
                    .scaledToFit()
                    .frame(width: size, height: size)
                    .padding(DesignTokens.Spacing.sm)
                    .background(Color.white, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
                    .overlay(
                        RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                            .stroke(DesignTokens.subtleBorder, lineWidth: 1)
                    )
            } else {
                ContentUnavailableView(
                    "无法生成二维码",
                    systemImage: "qrcode",
                    description: Text("请使用上方恢复码或助记词配对。")
                )
                .frame(width: size, height: size)
            }
        }
    }

    public nonisolated static func makeQRCodeCGImage(from string: String) -> CGImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(string.utf8)
        filter.correctionLevel = "M"
        guard let outputImage = filter.outputImage else { return nil }
        let scaled = outputImage.transformed(by: CGAffineTransform(scaleX: 8, y: 8))
        let context = CIContext()
        return context.createCGImage(scaled, from: scaled.extent)
    }
}

/// Cross-platform QR code extractor from an image file (for macOS or camera-less iOS fallback).
public enum SyncQrImageDecoder {
    public static func decodeFirstQRCode(from imageData: Data) -> String? {
        guard let ciImage = CIImage(data: imageData) else { return nil }
        let context = CIContext()
        let detector = CIDetector(
            ofType: CIDetectorTypeQRCode,
            context: context,
            options: [CIDetectorAccuracy: CIDetectorAccuracyHigh]
        )
        let features = detector?.features(in: ciImage) ?? []
        for case let qr as CIQRCodeFeature in features {
            if let message = qr.messageString, !message.isEmpty {
                return message
            }
        }
        return nil
    }
}

// MARK: - Live camera QR scanner (#if os(iOS), P2-4)

#if os(iOS)
/// Live QR scanner backed by `VisionKit.DataScannerViewController`.
/// Isolated under `#if os(iOS)` and runtime-gated by `isSupported && isAvailable`.
public struct SyncQrScannerView: View {
    public let onScanned: (String) -> Void
    public let onCancel: () -> Void

    @State private var lastRejectedHint: String?

    public init(
        onScanned: @escaping (String) -> Void,
        onCancel: @escaping () -> Void
    ) {
        self.onScanned = onScanned
        self.onCancel = onCancel
    }

    public static var isScannerAvailable: Bool {
        DataScannerViewController.isSupported && DataScannerViewController.isAvailable
    }

    public var body: some View {
        NavigationStack {
            Group {
                if Self.isScannerAvailable {
                    ZStack(alignment: .bottom) {
                        DataScannerRepresentable { scannedText in
                            let trimmed = scannedText.trimmingCharacters(in: .whitespacesAndNewlines)
                            if SyncKeyCodec.masterKey(fromPairingURI: trimmed) != nil
                                || SyncKeyCodec.masterKey(fromRecoveryCode: trimmed) != nil {
                                onScanned(trimmed)
                            } else {
                                lastRejectedHint = "识别到非 Holm 配对二维码，请对准同步配对码"
                            }
                        }
                        .ignoresSafeArea()

                        VStack(spacing: DesignTokens.Spacing.xs) {
                            Text("请对准另一台设备上的 Holm 配对二维码")
                                .font(.footnote.weight(.medium))
                                .foregroundStyle(.white)
                            if let lastRejectedHint {
                                Text(lastRejectedHint)
                                    .font(.caption)
                                    .foregroundStyle(.yellow)
                            }
                        }
                        .padding(.horizontal, DesignTokens.Spacing.md)
                        .padding(.vertical, DesignTokens.Spacing.sm)
                        .background(.black.opacity(0.68), in: Capsule())
                        .padding(.bottom, DesignTokens.Spacing.xl)
                    }
                } else {
                    ContentUnavailableView(
                        "当前设备不支持实时扫码",
                        systemImage: "camera.viewfinder",
                        description: Text("请返回使用 12 词助记词、HLMK1 恢复码粘贴或选择二维码图片导入。")
                    )
                    .padding()
                }
            }
            .navigationTitle("扫码配对")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("取消") { onCancel() }
                }
            }
        }
    }
}

private struct DataScannerRepresentable: UIViewControllerRepresentable {
    let onRecognized: @MainActor (String) -> Void

    func makeCoordinator() -> Coordinator {
        Coordinator(onRecognized: onRecognized)
    }

    func makeUIViewController(context: Context) -> DataScannerViewController {
        let controller = DataScannerViewController(
            recognizedDataTypes: [.barcode(symbologies: [.qr])],
            qualityLevel: .balanced,
            recognizesMultipleItems: false,
            isHighFrameRateTrackingEnabled: false,
            isPinchToZoomEnabled: true,
            isGuidanceEnabled: true,
            isHighlightingEnabled: true
        )
        controller.delegate = context.coordinator
        try? controller.startScanning()
        return controller
    }

    func updateUIViewController(_ uiViewController: DataScannerViewController, context: Context) {
        if !uiViewController.isScanning {
            try? uiViewController.startScanning()
        }
    }

    static func dismantleUIViewController(_ uiViewController: DataScannerViewController, coordinator: Coordinator) {
        uiViewController.stopScanning()
    }

    @MainActor
    final class Coordinator: NSObject, DataScannerViewControllerDelegate {
        private let onRecognized: @MainActor (String) -> Void
        private var didDeliverValidPayload = false

        init(onRecognized: @escaping @MainActor (String) -> Void) {
            self.onRecognized = onRecognized
        }

        func dataScanner(
            _ dataScanner: DataScannerViewController,
            didAdd addedItems: [RecognizedItem],
            allItems: [RecognizedItem]
        ) {
            handle(items: addedItems, scanner: dataScanner)
        }

        func dataScanner(_ dataScanner: DataScannerViewController, didTapOn item: RecognizedItem) {
            handle(items: [item], scanner: dataScanner)
        }

        private func handle(items: [RecognizedItem], scanner: DataScannerViewController) {
            guard !didDeliverValidPayload else { return }
            for item in items {
                if case let .barcode(barcode) = item,
                   let payload = barcode.payloadStringValue,
                   !payload.isEmpty {
                    let trimmed = payload.trimmingCharacters(in: .whitespacesAndNewlines)
                    if SyncKeyCodec.masterKey(fromPairingURI: trimmed) != nil
                        || SyncKeyCodec.masterKey(fromRecoveryCode: trimmed) != nil {
                        didDeliverValidPayload = true
                        scanner.stopScanning()
                    }
                    onRecognized(trimmed)
                    return
                }
            }
        }
    }
}
#endif
