# Generated from site/release.json by scripts/render-homebrew-cask.py.
# Do not edit manually; re-run the generator after updating site/release.json.

cask "holm" do
  version "1.2.0"
  sha256 "3a9fdd2d1af05059a56b986f35da85c7b70cd1b81c55350d46232d62edac8dcf"

  url "https://github.com/tony-sha/holm/releases/download/v#{version}/Holm-#{version}-macos-arm64.dmg",
      verified: "github.com/tony-sha/holm/"
  name "Holm"
  desc "Native A2UI & MCP UI shell for Claude Code & Codex"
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
    Verify the download checksum against: https://github.com/tony-sha/holm/releases/download/v1.2.0/SHA256SUMS.txt
    Installation and Gatekeeper notes: https://github.com/tony-sha/holm/blob/main/docs/launch/INSTALL.md
  EOS
end
