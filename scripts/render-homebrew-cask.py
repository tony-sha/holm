#!/usr/bin/env python3
"""Render packaging/homebrew/Casks/holm.rb from site/release.json (read-only).

Never modifies site/release.json. Use `--check` to detect drift between
site/release.json and the checked-in Cask recipe.
"""
import argparse
import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
RELEASE_JSON = ROOT / "site/release.json"
DEFAULT_OUTPUT = ROOT / "packaging/homebrew/Casks/holm.rb"
SHA256_RE = re.compile(r"^[0-9a-f]{64}$")


def parse_sha256_file(path):
    text = pathlib.Path(path).read_text(encoding="utf-8")
    for line in text.splitlines():
        token = line.strip().split()[0].lower() if line.strip() else ""
        if SHA256_RE.match(token):
            return token
    raise SystemExit(f"ERROR: No valid 64-hex SHA-256 digest found in {path}")


def resolve_sha256(release, args):
    if args.sha256:
        value = args.sha256.strip().lower()
        if not SHA256_RE.match(value):
            raise SystemExit(f"ERROR: --sha256 must be 64 lowercase hex characters (got '{args.sha256}')")
        return value
    if args.sha256_file:
        return parse_sha256_file(args.sha256_file)
    for key in ("dmg_sha256", "sha256"):
        candidate = str(release.get(key) or "").strip().lower()
        if SHA256_RE.match(candidate):
            return candidate
    return None


def render_cask(release, sha256_hex):
    tag = str(release["tag"]).strip()
    version = tag.lstrip("v")
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise SystemExit(f"ERROR: Unexpected release tag format in site/release.json: {tag!r}")
    dmg_url = str(release["dmg_url"]).strip()
    # Replace exact version in URL with Homebrew interpolation #{version} when possible.
    url_template = dmg_url.replace(tag, "v#{version}").replace(version, "#{version}")
    checksums_url = str(release.get("checksums_url") or "").strip()

    dev_id = bool(release.get("developer_id_signed", False))
    notarized = bool(release.get("notarized", False))

    if sha256_hex:
        sha_block = f'  sha256 "{sha256_hex}"'
    else:
        comment = (
            "  # site/release.json does not yet pin dmg_sha256; pass --sha256-file SHA256SUMS.txt "
            "when publishing to a tap."
        )
        sha_block = f"{comment}\n  sha256 :no_check"

    if dev_id and notarized:
        caveat_lines = [
            "    Holm #{version} is Developer ID signed and notarized.",
        ]
    else:
        caveat_lines = [
            "    Holm #{version} is currently ad-hoc signed and NOT notarized.",
        ]
        if checksums_url:
            caveat_lines.append(f"    Verify the download checksum against: {checksums_url}")
        caveat_lines.append(
            "    Installation and Gatekeeper notes: https://github.com/tony-sha/holm/blob/main/docs/launch/INSTALL.md"
        )

    caveats = "\n".join(caveat_lines)

    return f'''# Generated from site/release.json by scripts/render-homebrew-cask.py.
# Do not edit manually; re-run the generator after updating site/release.json.

cask "holm" do
  version "{version}"
{sha_block}

  url "{url_template}",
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
  binary "#{{appdir}}/Holm.app/Contents/Helpers/holm"

  zap trash: [
    "~/Library/Application Support/Holm",
    "~/Library/Caches/dev.holm.app",
    "~/Library/Preferences/dev.holm.app.plist",
    "~/Library/Saved Application State/dev.holm.app.savedState",
  ]

  caveats <<~EOS
{caveats}
  EOS
end
'''


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--release-json", default=str(RELEASE_JSON), help="Path to release.json (read-only)")
    parser.add_argument("--output", default=str(DEFAULT_OUTPUT), help="Output Cask file path")
    parser.add_argument("--sha256", default=None, help="Optional 64-hex SHA-256 digest override for the DMG")
    parser.add_argument("--sha256-file", default=None, help="Optional SHA256SUMS.txt file to read the DMG digest from")
    parser.add_argument("--check", action="store_true", help="Fail if output file differs from the rendered Cask")
    args = parser.parse_args()

    release_path = pathlib.Path(args.release_json)
    if not release_path.is_file():
        raise SystemExit(f"ERROR: Release metadata file not found: {release_path}")

    release = json.loads(release_path.read_text(encoding="utf-8"))
    sha256_hex = resolve_sha256(release, args)
    rendered = render_cask(release, sha256_hex)
    output_path = pathlib.Path(args.output)

    if args.check:
        if not output_path.is_file():
            raise SystemExit(f"ERROR: Cask file missing: {output_path}. Run scripts/render-homebrew-cask.py.")
        existing = output_path.read_text(encoding="utf-8")
        if existing != rendered:
            raise SystemExit(
                f"ERROR: {output_path} is out of sync with {release_path}. "
                "Re-run: python3 scripts/render-homebrew-cask.py"
            )
        print(f"OK: {output_path} matches {release_path} (sha256={'pinned' if sha256_hex else ':no_check'})")
        return

    output_path.parent.mkdir(parents=True, exist_ok=True)
    output_path.write_text(rendered, encoding="utf-8")
    print(f"Wrote {output_path} (version={str(release['tag']).lstrip('v')}, sha256={'pinned' if sha256_hex else ':no_check'})")


if __name__ == "__main__":
    main()
