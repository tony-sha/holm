# Generated from site/release.json by scripts/render-homebrew-cask.py.
# Do not edit manually; re-run the generator after updating site/release.json.

cask "holm" do
  version "1.0.0"
  sha256 "a77a6871b7d10a6d9082bd9860b3917d014ed6822018e17aba0aaab016433b59"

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

  zap trash: [
    "~/Library/Application Support/Holm",
    "~/Library/Caches/dev.holm.app",
    "~/Library/Preferences/dev.holm.app.plist",
    "~/Library/Saved Application State/dev.holm.app.savedState",
  ]

  caveats <<~EOS
    Holm #{version} is currently ad-hoc signed and NOT notarized.
    Verify the download checksum against: https://github.com/tony-sha/holm/releases/download/v1.0.0/SHA256SUMS.txt
    Installation and Gatekeeper notes: https://github.com/tony-sha/holm/blob/main/docs/launch/INSTALL.md
  EOS
end
