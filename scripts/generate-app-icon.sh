#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SVG_PATH="$ROOT_DIR/docs/assets/holm-icon.svg"
OUTPUT_ICNS="$ROOT_DIR/apple/HolmApp/Resources/AppIcon.icns"
IOS_APPICONSET="$ROOT_DIR/apple/HolmApp/Resources/Assets.xcassets/AppIcon.appiconset"
PNG_OUT=""
GEN_MACOS=1
GEN_IOS=1

while [ "$#" -gt 0 ]; do
  case "$1" in
    --input)
      SVG_PATH="$2"
      shift 2
      ;;
    --output)
      OUTPUT_ICNS="$2"
      shift 2
      ;;
    --png-out)
      PNG_OUT="$2"
      shift 2
      ;;
    --ios-appiconset)
      IOS_APPICONSET="$2"
      shift 2
      ;;
    --no-ios)
      GEN_IOS=0
      shift
      ;;
    --no-macos)
      GEN_MACOS=0
      shift
      ;;
    -h|--help)
      cat <<'EOF'
Usage: ./scripts/generate-app-icon.sh [--input <svg>] [--output <icns>] [--png-out <png>]
                                      [--ios-appiconset <dir>] [--no-ios] [--no-macos]

macOS: renders docs/assets/holm-icon.svg to a 1024x1024 RGBA PNG via macOS native WebKit,
       builds the standard 10-size AppIcon.iconset with sips, and packages AppIcon.icns
       with iconutil (rounded squircle with transparent margin).
iOS:   renders a full-bleed, fully opaque variant (no rounded corners / no transparent
       pixels; iOS applies its own mask) and writes a strict 24-bit RGB, alpha-free
       AppIcon-1024.png + Contents.json into the .appiconset directory
       (default: apple/HolmApp/Resources/Assets.xcassets/AppIcon.appiconset).
EOF
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 1
      ;;
  esac
done

if [ ! -f "$SVG_PATH" ]; then
  echo "ERROR: Source SVG not found at $SVG_PATH" >&2
  exit 1
fi

for cmd in swift sips iconutil; do
  if ! command -v "$cmd" >/dev/null 2>&1; then
    echo "ERROR: Required macOS tool not found: $cmd" >&2
    exit 1
  fi
done

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/holm-icon.XXXXXX")"
trap 'rm -rf "$TMP_DIR"' EXIT

RENDER_SWIFT="$TMP_DIR/render_svg.swift"
MASTER_PNG="$TMP_DIR/holm-icon-1024.png"
ICONSET_DIR="$TMP_DIR/AppIcon.iconset"

cat > "$RENDER_SWIFT" <<'EOF'
import AppKit
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers
import WebKit

final class SvgRenderer: NSObject, WKNavigationDelegate {
    private let webView: WKWebView
    private let outputPath: String
    private let size: Int
    private let opaque: Bool

    init(svgContent: String, outputPath: String, size: Int, opaque: Bool) {
        self.outputPath = outputPath
        self.size = size
        self.opaque = opaque
        let config = WKWebViewConfiguration()
        self.webView = WKWebView(
            frame: NSRect(x: 0, y: 0, width: size, height: size),
            configuration: config
        )
        super.init()
        self.webView.setValue(false, forKey: "drawsBackground")
        self.webView.navigationDelegate = self

        let html = """
        <!DOCTYPE html>
        <html>
        <head>
        <meta charset="utf-8">
        <style>
          html, body {
            margin: 0;
            padding: 0;
            width: \(size)px;
            height: \(size)px;
            background: transparent;
            overflow: hidden;
          }
          svg {
            display: block;
            width: \(size)px;
            height: \(size)px;
          }
        </style>
        </head>
        <body>\(svgContent)</body>
        </html>
        """
        self.webView.loadHTMLString(html, baseURL: nil)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        let snapConfig = WKSnapshotConfiguration()
        snapConfig.rect = CGRect(x: 0, y: 0, width: size, height: size)
        snapConfig.snapshotWidth = NSNumber(value: size)
        webView.takeSnapshot(with: snapConfig) { image, error in
            if let error {
                fputs("ERROR: WKWebView snapshot failed: \(error)\n", stderr)
                exit(1)
            }
            guard let image else {
                fputs("ERROR: WKWebView snapshot returned nil image\n", stderr)
                exit(1)
            }
            if self.opaque {
                self.writeOpaqueRGB(image)
            }
            guard let rep = NSBitmapImageRep(
                bitmapDataPlanes: nil,
                pixelsWide: self.size,
                pixelsHigh: self.size,
                bitsPerSample: 8,
                samplesPerPixel: 4,
                hasAlpha: true,
                isPlanar: false,
                colorSpaceName: .deviceRGB,
                bytesPerRow: 0,
                bitsPerPixel: 0
            ) else {
                fputs("ERROR: Failed to allocate NSBitmapImageRep\n", stderr)
                exit(1)
            }
            rep.size = NSSize(width: self.size, height: self.size)
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
            image.draw(
                in: NSRect(x: 0, y: 0, width: self.size, height: self.size),
                from: NSRect(origin: .zero, size: image.size),
                operation: .copy,
                fraction: 1.0
            )
            NSGraphicsContext.restoreGraphicsState()

            guard let pngData = rep.representation(using: .png, properties: [:]) else {
                fputs("ERROR: Failed to encode PNG\n", stderr)
                exit(1)
            }
            do {
                try pngData.write(to: URL(fileURLWithPath: self.outputPath))
                exit(0)
            } catch {
                fputs("ERROR: Failed to write PNG: \(error)\n", stderr)
                exit(1)
            }
        }
    }

    /// iOS App Store icons must be fully opaque. NSGraphicsContext cannot produce
    /// alpha-less bitmaps, so draw into a CGContext with `noneSkipLast`, pre-filled with
    /// the brand background colour, and export through ImageIO as 24-bit RGB.
    private func writeOpaqueRGB(_ image: NSImage) -> Never {
        guard let cgImage = image.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
            fputs("ERROR: Failed to obtain CGImage from snapshot\n", stderr)
            exit(1)
        }
        let bitmapInfo = CGBitmapInfo.byteOrder32Big.rawValue | CGImageAlphaInfo.noneSkipLast.rawValue
        guard let ctx = CGContext(
            data: nil,
            width: size,
            height: size,
            bitsPerComponent: 8,
            bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: bitmapInfo
        ) else {
            fputs("ERROR: Failed to create opaque CGContext\n", stderr)
            exit(1)
        }
        ctx.setFillColor(CGColor(red: 0x0B / 255.0, green: 0x19 / 255.0, blue: 0x26 / 255.0, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: size, height: size))
        ctx.interpolationQuality = .high
        ctx.draw(cgImage, in: CGRect(x: 0, y: 0, width: size, height: size))
        guard let flattened = ctx.makeImage(),
              let dest = CGImageDestinationCreateWithURL(
                  URL(fileURLWithPath: outputPath) as CFURL,
                  UTType.png.identifier as CFString,
                  1,
                  nil
              )
        else {
            fputs("ERROR: Failed to create PNG destination\n", stderr)
            exit(1)
        }
        CGImageDestinationAddImage(dest, flattened, nil)
        guard CGImageDestinationFinalize(dest) else {
            fputs("ERROR: Failed to write opaque PNG\n", stderr)
            exit(1)
        }
        exit(0)
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        fputs("ERROR: WKWebView navigation failed: \(error)\n", stderr)
        exit(1)
    }
}

let args = CommandLine.arguments
guard args.count >= 3 else {
    fputs("Usage: render_svg.swift <input.svg> <output.png> [size] [macos|ios]\n", stderr)
    exit(1)
}
var svgContent = try String(contentsOfFile: args[1], encoding: .utf8)
let outputPath = args[2]
let size = args.count >= 4 ? (Int(args[3]) ?? 1024) : 1024
let opaque = args.count >= 5 && args[4] == "ios"

if opaque {
    // Full-bleed variant: drop the rounded squircle backdrop + its glow border, paint the
    // gradient over the whole canvas and crop the viewBox to the squircle's extent so no
    // corner shows through.
    var lines = svgContent.components(separatedBy: "\n")
    var replaced = 0
    var output: [String] = []
    for line in lines {
        if line.contains("rx=\"28\"") && line.contains("url(#bgGrad)") {
            output.append("  <rect x=\"0\" y=\"0\" width=\"128\" height=\"128\" fill=\"url(#bgGrad)\" />")
            replaced += 1
        } else if line.contains("rx=\"27.25\"") && line.contains("url(#borderGlow)") {
            replaced += 1
        } else {
            output.append(line)
        }
    }
    lines = output
    svgContent = lines.joined(separator: "\n")
    guard replaced == 2, svgContent.contains("viewBox=\"0 0 128 128\"") else {
        fputs("ERROR: holm-icon.svg layout changed; cannot derive full-bleed iOS variant\n", stderr)
        exit(1)
    }
    svgContent = svgContent.replacingOccurrences(of: "viewBox=\"0 0 128 128\"", with: "viewBox=\"4 4 120 120\"")
}

let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let renderer = SvgRenderer(svgContent: svgContent, outputPath: outputPath, size: size, opaque: opaque)
withExtendedLifetime(renderer) {
    RunLoop.main.run(until: Date(timeIntervalSinceNow: 20))
}
fputs("ERROR: Timed out rendering SVG\n", stderr)
exit(1)
EOF

generate_macos_icns() {
echo "==> Rendering $SVG_PATH to 1024x1024 PNG..."
swift "$RENDER_SWIFT" "$SVG_PATH" "$MASTER_PNG" 1024

WIDTH="$(sips -g pixelWidth "$MASTER_PNG" | awk '/pixelWidth:/ {print $2}')"
HEIGHT="$(sips -g pixelHeight "$MASTER_PNG" | awk '/pixelHeight:/ {print $2}')"
ALPHA="$(sips -g hasAlpha "$MASTER_PNG" | awk '/hasAlpha:/ {print $2}')"

if [ "$WIDTH" != "1024" ] || [ "$HEIGHT" != "1024" ] || [ "$ALPHA" != "yes" ]; then
  echo "ERROR: Invalid rendered master PNG (${WIDTH}x${HEIGHT}, hasAlpha=$ALPHA)" >&2
  exit 1
fi

if [ -n "$PNG_OUT" ]; then
  mkdir -p "$(dirname "$PNG_OUT")"
  cp "$MASTER_PNG" "$PNG_OUT"
  echo "==> Saved 1024x1024 PNG to $PNG_OUT"
fi

echo "==> Generating 10-size AppIcon.iconset..."
mkdir -p "$ICONSET_DIR"
cp "$MASTER_PNG" "$ICONSET_DIR/icon_512x512@2x.png"

resize_icon() {
  local px="$1"
  local name="$2"
  sips -z "$px" "$px" "$MASTER_PNG" --out "$ICONSET_DIR/$name" >/dev/null
}

resize_icon 16  "icon_16x16.png"
resize_icon 32  "icon_16x16@2x.png"
resize_icon 32  "icon_32x32.png"
resize_icon 64  "icon_32x32@2x.png"
resize_icon 128 "icon_128x128.png"
resize_icon 256 "icon_128x128@2x.png"
resize_icon 256 "icon_256x256.png"
resize_icon 512 "icon_256x256@2x.png"
resize_icon 512 "icon_512x512.png"

echo "==> Packing $OUTPUT_ICNS with iconutil..."
mkdir -p "$(dirname "$OUTPUT_ICNS")"
iconutil -c icns "$ICONSET_DIR" -o "$OUTPUT_ICNS"

echo "==> Generated app icon successfully: $OUTPUT_ICNS"
}

generate_ios_appiconset() {
  local ios_png="$IOS_APPICONSET/AppIcon-1024.png"
  echo "==> Rendering full-bleed opaque iOS icon (24-bit RGB, no alpha)..."
  mkdir -p "$IOS_APPICONSET"
  swift "$RENDER_SWIFT" "$SVG_PATH" "$ios_png" 1024 ios

  local w h a
  w="$(sips -g pixelWidth "$ios_png" | awk '/pixelWidth:/ {print $2}')"
  h="$(sips -g pixelHeight "$ios_png" | awk '/pixelHeight:/ {print $2}')"
  a="$(sips -g hasAlpha "$ios_png" | awk '/hasAlpha:/ {print $2}')"
  if [ "$w" != "1024" ] || [ "$h" != "1024" ] || [ "$a" != "no" ]; then
    echo "ERROR: Invalid iOS icon (${w}x${h}, hasAlpha=$a); expected 1024x1024 hasAlpha=no" >&2
    exit 1
  fi

  cat > "$IOS_APPICONSET/Contents.json" <<'JSON'
{
  "images" : [
    {
      "filename" : "AppIcon-1024.png",
      "idiom" : "universal",
      "platform" : "ios",
      "size" : "1024x1024"
    }
  ],
  "info" : {
    "author" : "xcode",
    "version" : 1
  }
}
JSON
  echo "==> Generated iOS AppIcon.appiconset: $IOS_APPICONSET"
}

if [ "$GEN_MACOS" -eq 1 ]; then
  generate_macos_icns
fi
if [ "$GEN_IOS" -eq 1 ]; then
  generate_ios_appiconset
fi
