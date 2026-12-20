# Holm website

The site uses the existing Holm icon, two real native view captures, and no third-party web dependencies, fonts, analytics or APIs. English is the default at `/`; Simplified Chinese is at `/zh/`. All site assets and language links are relative, including at a GitHub project path such as `/holm/`.

## Build and preview

Requires Python 3.10+; no npm installation or credentials:

```sh
python3 scripts/build-site.py
python3 scripts/check-site.py
python3 -m http.server 4173 --bind 127.0.0.1 --directory build/site
```

Open `http://127.0.0.1:4173/` and `http://127.0.0.1:4173/zh/`. The source is `site/template.html`, `site/copy.json`, and `site/assets/`. Generated output stays under ignored `build/site/`. JavaScript only enhances the two-snapshot walkthrough and keeps the section hash during language changes. Both snapshots and both languages remain accessible without JavaScript.

## Reproduce the native media

On an Apple silicon Mac with the app build prerequisites:

```sh
./scripts/build-xcframework.sh --swift-out build/generated-bindings
swift run --package-path apple -c release HolmSiteCapture build/site-captures
```

`HolmSiteCapture` uses the production `ArenaRootView`, `GhostPreviewBanner`, UniFFI bridge, Rust engine, four validation gates and an isolated in-memory SQLite database. It installs the built-in seed and inserts seven synthetic coffee records on a fixed timeline (2026-12-19 12:00 UTC, offset 0). The preview uses `DemoScriptedLlmClient`: its output is scripted, not a remote model quality demonstration. No user database, preferences or Keychain is opened. An offscreen AppKit hosting view captures actual native controls; this is a view capture, not a screenshot of the full application shell. The web window frame is presentation chrome. The app's current labels remain Chinese in both website languages.

The tool emits PNG review files and SVG wrappers embedding those PNGs. Review the PNGs, then update `site/assets/local-island.svg` and `site/assets/ghost-preview.svg` with `apply_patch`. Never substitute fabricated product UI or user records. Rasterization can differ with macOS/SwiftUI versions; capture behavior and fixtures are reproducible, not guaranteed pixel-identical across OS versions.

## Release links

`site/release.json` deliberately starts in `source` state with no download URLs. The project uses the MIT License; public visibility and binary release remain separate owner decisions. After assets exist and the final distribution status is verified, set `status` to `published`, the versioned `tag`, the exact `dmg_url`, `checksums_url`, and truthful signing booleans, then run:

```sh
python3 scripts/build-site.py --verify-release
python3 scripts/check-site.py
```

The builder validates repository, version, filenames and signing consistency. The optional verification reads GitHub and requires a stable, non-draft release with nonempty assets. Only `published` state includes `/releases/latest`. A local ad hoc signature must never set either signing boolean to true. Update platform copy and the license note once owner decisions change. No automated release fetching happens in visitors' browsers.

## Hosting, when authorized

No deployment workflow is enabled by this change. [The deployment example](../docs/launch/pages.yml.example) can be installed as `.github/workflows/pages.yml` after the owner authorizes public deployment and selects GitHub Actions in Pages settings. It is manual only and rejects a private repository. The build artifact is `build/site`. No custom domain or DNS change is needed. See the [launch runbook](../docs/launch/RUNBOOK.md).
