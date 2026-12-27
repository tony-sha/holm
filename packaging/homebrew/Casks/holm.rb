# Generated from site/release.json by scripts/render-homebrew-cask.py.
# Do not edit manually; re-run the generator after updating site/release.json.

cask "holm" do
  version "1.1.0"
  sha256 "aca1da884cee541ee3880df4a7a07696877c1bf6f94d52f293f4173408f323e1"

  url "https://github.com/tony-sha/holm/releases/download/v#{version}/Holm-#{version}-macos-arm64.dmg",
      verified: "github.com/tony-sha/holm/"
  name "Holm"
  desc "Local-first, AI-malleable personal native tools powered by Rust and SQLite"
  homepage "https://github.com/tony-sha/holm"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: ">= :sequoia"
  depends_on arch: :arm64

  app "Holm.app"
  binary "#{appdir}/Holm.app/Contents/Helpers/holm"

  zap trash: [
    "~/Library/Application Support/Holm",
    "~/Library/Caches/dev.holm.app",
    "~/Library/Preferences/dev.holm.app.plist",
    "~/Library/Saved Application State/dev.holm.app.savedState",
  ]

  caveats <<~EOS
    Holm #{version} is currently ad-hoc signed and NOT notarized.
    Verify the download checksum against: https://github.com/tony-sha/holm/releases/download/v1.1.0/SHA256SUMS.txt
    Installation and Gatekeeper notes: https://github.com/tony-sha/holm/blob/main/docs/launch/INSTALL.md
  EOS
end
