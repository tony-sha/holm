# Homebrew Cask for Holm

This directory holds the canonical Homebrew Cask recipe template for Holm on macOS (Apple silicon, macOS 15+ Sequoia).

## Install Locally from This Repo

```bash
brew install --cask ./packaging/homebrew/Casks/holm.rb
```

## Updating & Drift Check

`packaging/homebrew/Casks/holm.rb` is generated deterministically from `site/release.json` (read-only; the script never edits `site/release.json`):

```bash
# Check for drift
python3 scripts/render-homebrew-cask.py --check

# Re-render after a release PR updates site/release.json
python3 scripts/render-homebrew-cask.py --sha256-file build/releases/<version>/SHA256SUMS.txt
```

When `site/release.json` includes a `dmg_sha256` field (64 lowercase hex characters), `render-homebrew-cask.py` pins it automatically. Otherwise it emits `sha256 :no_check` with an explicit comment and keeps the release checksum URL in `caveats`.

## Publishing a Homebrew Tap (`tony-sha/homebrew-holm`)

1. Create a public GitHub repository named `homebrew-holm` with a `Casks/` directory.
2. Copy the rendered `packaging/homebrew/Casks/holm.rb` (with a pinned 64-hex `sha256` from the verified release `SHA256SUMS.txt`) into `Casks/holm.rb`.
3. Run `brew style --fix Casks/holm.rb` and `brew audit --cask --strict Casks/holm.rb` before tagging or merging.
4. Users can then install via:

```bash
brew tap tony-sha/holm
brew install --cask holm
```

## Signing Status Note

The generated `caveats` block reflects `developer_id_signed` and `notarized` directly from `site/release.json`. Ad-hoc builds are clearly labeled as not notarized; never advertise notarization until the release DMG has passed `xcrun notarytool` and `xcrun stapler validate`.
