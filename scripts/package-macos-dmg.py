#!/usr/bin/env python3
"""Make a local, versioned arm64 DMG and checksums. Does not publish or notarize.

Uses the existing app packager. First dry run: python3 scripts/package-macos-dmg.py
This is a packaging rehearsal until ownership/licensing and distribution signing are settled.
"""
import argparse
import hashlib
import json
import pathlib
import plistlib
import re
import shutil
import subprocess
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[1]


def run(*args, **kwargs):
    return subprocess.check_output(args, cwd=ROOT, **kwargs)


def dependency_inventory(destination):
    metadata = json.loads(run("cargo", "metadata", "--format-version=1", "--offline"))
    dependencies = sorted((p for p in metadata["packages"] if p["source"]), key=lambda p: (p["name"], p["version"]))
    assert {p["version"] for p in dependencies if p["name"].startswith("uniffi")} == {"0.29.5"}, "Update exact UniFFI source/license references for this dependency resolution"
    notices = ["Holm third-party dependency inventory", "", "Resolved Cargo graph (including build and target-specific dependencies).",
               "Original license files are preserved in ThirdPartyLicenses. This is not a license grant for Holm.",
               "UniFFI MPL-2.0 source, including version 0.29.5: https://github.com/mozilla/uniffi-rs/tree/v0.29.5",
               "Corresponding source archives: https://crates.io/crates/uniffi_core/0.29.5 and the exact crate versions below.",
               "Bundled SQLite source/copyright: https://sqlite.org/copyright.html", ""]
    source_index = []
    for package in dependencies:
        label = package["name"] + "-" + package["version"]
        source = pathlib.Path(package["manifest_path"]).parent
        target = destination / "ThirdPartyLicenses" / label
        target.mkdir(parents=True, exist_ok=True)
        files = [p for p in source.iterdir() if p.is_file() and p.name.upper().startswith(("LICENSE", "COPYING", "NOTICE"))]
        for file in files:
            shutil.copyfile(file, target / file.name)
        source_url = "https://crates.io/crates/" + package["name"] + "/" + package["version"]
        notices += [label + " — " + (package["license"] or "UNDECLARED"), source_url,
                    package.get("repository") or "", "License files: " + (", ".join(p.name for p in files) or "see declared license and upstream source"), ""]
        source_index.append({"name": package["name"], "version": package["version"], "license": package["license"], "source": source_url})
    # UniFFI crates omit the license text from their crate archives; preserve the
    # upstream license for the exact resolved version in the rehearsal bundle.
    if any(package["license"] == "MPL-2.0" for package in dependencies):
        url = "https://raw.githubusercontent.com/mozilla/uniffi-rs/v0.29.5/LICENSE"
        with urllib.request.urlopen(url, timeout=30) as response:
            license_text = response.read()
        assert b"Mozilla Public License Version 2.0" in license_text
        (destination / "ThirdPartyLicenses" / "UniFFI-MPL-2.0.txt").write_bytes(license_text)
    (destination / "THIRD-PARTY-NOTICES.txt").write_text("\n".join(notices))
    (destination / "dependency-inventory.json").write_text(json.dumps(source_index, indent=2) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", default="0.3.0")
    parser.add_argument("--skip-app-build", action="store_true", help="Use an already packaged build/Holm.app")
    parser.add_argument("--output-dir", default=None, help="Output directory for DMG/checksums (defaults to build/releases/<version>)")
    args = parser.parse_args()
    assert re.fullmatch(r"\d+\.\d+\.\d+", args.version), "Use the app's numeric semantic version"
    if not args.skip_app_build:
        subprocess.run(["bash", "scripts/package-macos-app.sh", "--release"], cwd=ROOT, check=True)
    app = ROOT / "build/Holm.app"
    with (app / "Contents/Info.plist").open("rb") as file:
        info = plistlib.load(file)
    assert info["CFBundleShortVersionString"] == args.version, "App version must match DMG version; update the packager first"
    architectures = run("lipo", "-archs", str(app / "Contents/MacOS/Holm")).decode().strip()
    assert architectures == "arm64", "This packager only advertises the verified arm64 target"
    run("codesign", "--verify", "--deep", "--strict", str(app))
    signature = subprocess.run(["codesign", "-dvv", str(app)], capture_output=True, text=True, check=True).stderr
    assert "Signature=adhoc" in signature, "This rehearsal expects the current ad hoc packager; review a signed pipeline separately"
    output = pathlib.Path(args.output_dir).resolve() if args.output_dir else ROOT / "build/releases" / args.version
    stage = output / "stage"
    if stage.exists():
        shutil.rmtree(stage)
    stage.mkdir(parents=True)
    shutil.copytree(app, stage / "Holm.app", symlinks=True)
    (stage / "Applications").symlink_to("/Applications")
    (stage / "INSTALL.txt").write_text(
        f"Holm {args.version} — arm64 / macOS 15+\n"
        "Ad hoc signed. Not Developer ID signed. Not notarized.\n"
        "Licensed under the MIT License (Copyright (c) 2026 tony-sha).\n"
        "Drag Holm.app into Applications. On first launch, review the release installation notes for Gatekeeper.\n"
        "Source build instructions: https://github.com/tony-sha/holm/blob/main/docs/launch/INSTALL.md\n"
        f"Holm {args.version}（Apple 芯片 / macOS 15+）：ad hoc 签名，未公证，MIT 许可证。\n"
        "将 Holm.app 拖入 Applications；首次打开如遇 Gatekeeper 提示，请参阅 Release 安装说明。\n"
    )
    dependency_inventory(stage)
    shutil.copyfile(ROOT / "Cargo.lock", stage / "Cargo.lock")
    image = output / ("Holm-" + args.version + "-macos-arm64.dmg")
    subprocess.run(["hdiutil", "create", "-ov", "-volname", "Holm " + args.version,
                    "-srcfolder", str(stage), "-format", "UDZO", str(image)], check=True)
    digest = hashlib.sha256(image.read_bytes()).hexdigest()
    (output / "SHA256SUMS.txt").write_text(digest + "  " + image.name + "\n")
    inventory = {"version": args.version, "architecture": architectures, "git_commit": run("git", "rev-parse", "HEAD").decode().strip(),
                 "dirty_worktree": bool(run("git", "status", "--porcelain")), "developer_id_signed": False, "notarized": False,
                 "license": "MIT", "distribution_status": "private-rehearsal", "sha256": digest}
    (output / "build-info.json").write_text(json.dumps(inventory, indent=2) + "\n")
    display_path = image.relative_to(ROOT) if image.is_relative_to(ROOT) else image
    print("Created " + str(display_path) + "; verify with shasum -a 256 -c SHA256SUMS.txt")
    print("Private rehearsal only: signing, license approval and final source revision remain release gates.")


if __name__ == "__main__":
    main()
