# Release Signing, Notarization, and Distribution Channels

This guide documents how Holm signs, notarizes, packages, and publishes releases across macOS, Homebrew, iOS TestFlight / App Store, and Android / F-Droid without ever committing secrets, certificates, or personal identifiers to the repository.

Run the read-only pre-release verification script at any time:

```bash
python3 scripts/check-release-prereqs.py
# Require signing credentials and vendored MPL-2.0 license text:
python3 scripts/check-release-prereqs.py --strict
```

## 1. macOS Conditional Developer ID Signing & Notarization

`scripts/package-macos-app.sh` and `scripts/package-macos-dmg.py` support two honest modes:

- **Ad-hoc fallback (default when signing env vars are unset):** Builds and strips the arm64 binary, scrubs local build paths, verifies zero `/Users/` or username strings in the binary, and signs with `codesign --force --deep --sign -`. `build-info.json` honestly records `"developer_id_signed": false` and `"notarized": false`.
- **Developer ID + notarization (when credentials are provided):** Enables hardened runtime (`--options runtime --timestamp`), signs nested code inside-out, builds the DMG, submits to Apple `notarytool --wait`, staples the ticket, and validates it with `xcrun stapler validate`.

### Environment Variables

Never commit real certificate names, Team IDs, passwords, or `.p8` files. Supply them at runtime or through CI Secrets:

| Variable | Purpose |
| --- | --- |
| `APPLE_SIGNING_IDENTITY` | Signing identity string for your Developer ID Application certificate (`DEVELOPER_ID_APPLICATION` is also accepted as a fallback alias). |
| `APPLE_ENTITLEMENTS_PATH` | Optional path to a `.entitlements` plist when signing with Developer ID. |
| `APPLE_NOTARY_KEYCHAIN_PROFILE` | Keychain profile name created with `xcrun notarytool store-credentials`. |
| `APPLE_API_KEY_PATH` | Alternative to keychain profile: path to the App Store Connect `.p8` API key file. |
| `APPLE_API_KEY_ID` | Alternative to keychain profile: App Store Connect API Key ID. |
| `APPLE_API_ISSUER` | Alternative to keychain profile: App Store Connect Issuer ID. |
| `HOLM_VERSION` | Optional override for `CFBundleShortVersionString` (defaults to `MARKETING_VERSION` in `apple/Config/Base.xcconfig`). |
| `HOLM_BUILD_NUMBER` | Optional override for `CFBundleVersion` (defaults to `CURRENT_PROJECT_VERSION` in `apple/Config/Base.xcconfig`). |

### Build Commands

```bash
# Unprivileged local rehearsal (honest ad-hoc, offline, zero network)
python3 scripts/package-macos-dmg.py --version 0.3.0

# Signed & notarized release using a stored Keychain profile
export APPLE_SIGNING_IDENTITY="<your Developer ID identity>"
export APPLE_NOTARY_KEYCHAIN_PROFILE="<your keychain profile>"
python3 scripts/package-macos-dmg.py --version 0.3.0 --notarize --require-mpl-text
```

`scripts/package-macos-dmg.py` never modifies `site/release.json`. Update `site/release.json` only in an explicit release PR after uploading the DMG and verifying `SHA256SUMS.txt`.

## 2. Homebrew Cask

The canonical Cask template lives at `packaging/homebrew/Casks/holm.rb` and is rendered deterministically from `site/release.json` by `scripts/render-homebrew-cask.py` (strictly read-only with respect to `site/release.json`):

```bash
# Verify no drift against site/release.json
python3 scripts/render-homebrew-cask.py --check

# Re-render after a release PR updates site/release.json (and pin the DMG SHA-256)
python3 scripts/render-homebrew-cask.py --sha256-file build/releases/0.3.0/SHA256SUMS.txt
```

See `packaging/homebrew/README.md` for local installation and tap publication instructions.

## 3. iOS App Store / TestFlight

- **Privacy manifest:** `apple/HolmApp/iOS/PrivacyInfo.xcprivacy` declares `NSPrivacyTracking = false`, no tracking domains, no developer-collected data types, `UserDefaults` (`CA92.1`), and file timestamp access (`C617.1`).
- **Export options template:** `packaging/ios/ExportOptions-AppStore.plist` uses the placeholder `YOUR_TEAM_ID`. Never commit a real Apple Team ID.
- **Archive & upload:** Set `APPLE_TEAM_ID` and run `scripts/archive-ios-testflight.sh`:

```bash
export APPLE_TEAM_ID="XXXXXXXXXX"
./scripts/archive-ios-testflight.sh --export
```

The script substitutes `APPLE_TEAM_ID` into a temporary copy of `ExportOptions-AppStore.plist` that is removed on exit so the checked-in template remains clean.

## 4. Android Release Signing, R8/ProGuard & F-Droid

`android/app/build.gradle.kts` enables R8 code shrinking (`isMinifyEnabled = true`) with explicit keep rules in `android/app/proguard-rules.pro` covering UniFFI / JNA (`uniffi.holm_ffi.**`, `com.sun.jna.**`), ZXing, CameraX, Glance AppWidget, WorkManager workers, Kotlin Serialization, and Jetpack Compose.

Release signing is configured conditionally via environment variables:

| Variable | Purpose |
| --- | --- |
| `HOLM_ANDROID_KEYSTORE_PATH` | Path to the release `.jks` or `.keystore` file. |
| `HOLM_ANDROID_KEYSTORE_PASSWORD` | Keystore password. |
| `HOLM_ANDROID_KEY_ALIAS` | Key alias inside the keystore. |
| `HOLM_ANDROID_KEY_PASSWORD` | Private key password for the alias. |

When these variables are unset (or the keystore path does not exist), `:app:assembleRelease` produces an unsigned minified APK so CI verifies ProGuard rules on every pull request without needing secrets.

Store metadata for F-Droid / IzzyOnDroid lives under `fastlane/metadata/android/{en-US,zh-CN}/`. Keep `short_description.txt` within 80 characters and avoid Google Play Services dependencies (enforced by `.github/workflows/android-ci.yml`).

## 5. Third-Party Licenses & Offline Compliance

- `THIRD_PARTY_LICENSES.md` inventories the offline Cargo graph (including `uniffi* 0.29.5` under MPL-2.0, `unicode-ident` Unicode-3.0 terms, and `libsqlite3-sys` bundled SQLite) and Android dependencies (including ZXing Apache-2.0 and JNA).
- `scripts/package-macos-dmg.py` performs zero network requests. Before publishing a public binary release, place the verbatim Mozilla Public License 2.0 text at `packaging/licenses/UniFFI-MPL-2.0.txt` and pass `--require-mpl-text`.
