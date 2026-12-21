# iOS App Store & TestFlight Packaging

## Privacy Manifest

`apple/HolmApp/iOS/PrivacyInfo.xcprivacy` declares:

- `NSPrivacyTracking = false` (no cross-app tracking or ad SDKs)
- `NSPrivacyTrackingDomains = []`
- `NSPrivacyCollectedDataTypes = []` (all records remain local in SQLite; optional E2EE sync writes only to storage configured by the user)
- Required-reason APIs:
  - `NSPrivacyAccessedAPICategoryUserDefaults` (`CA92.1` — app-owned preferences such as language override, theme, and model provider config)
  - `NSPrivacyAccessedAPICategoryFileTimestamp` (`C617.1` — file timestamps inside the app container)

Validate locally with:

```bash
plutil -lint apple/HolmApp/iOS/PrivacyInfo.xcprivacy
plutil -lint packaging/ios/ExportOptions-AppStore.plist
```

## Archiving for TestFlight

Set your 10-character Apple Developer Team ID in the environment (never commit it to git or edit `packaging/ios/ExportOptions-AppStore.plist` directly):

```bash
export APPLE_TEAM_ID="XXXXXXXXXX"
./scripts/archive-ios-testflight.sh --export
```

The script substitutes `APPLE_TEAM_ID` into a temporary copy of `packaging/ios/ExportOptions-AppStore.plist` and deletes the temporary file on exit.

## Integrator Wiring Note

When updating `scripts/gen_xcodeproj.py` (owned by WS-A / Integrator), register `apple/HolmApp/iOS/PrivacyInfo.xcprivacy` as a bundled resource in the iOS app target (and optionally the macOS app target).
