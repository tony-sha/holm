#!/usr/bin/env python3
"""Build a local, versioned arm64 macOS DMG with checksums and honest signing metadata.

Never modifies site/release.json and performs zero network requests during packaging.
When APPLE_SIGNING_IDENTITY (or DEVELOPER_ID_APPLICATION) is set and the packaged app is
signed with a Developer ID certificate, this script optionally submits the DMG to Apple
notarization via `xcrun notarytool submit --wait` and staples the ticket via
`xcrun stapler staple`. Otherwise it honestly records ad-hoc / unnotarized metadata.
"""
import argparse
import hashlib
import json
import os
import pathlib
import plistlib
import re
import shutil
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[1]
VENDORED_MPL_TEXT = ROOT / "packaging/licenses/UniFFI-MPL-2.0.txt"


def run(*args, **kwargs):
    return subprocess.check_output(args, cwd=ROOT, **kwargs)


def read_default_version():
    xcconfig = ROOT / "apple/Config/Base.xcconfig"
    if xcconfig.is_file():
        match = re.search(r"^\s*MARKETING_VERSION\s*=\s*(\d+\.\d+\.\d+)\s*$", xcconfig.read_text(encoding="utf-8"), re.M)
        if match:
            return match.group(1)
    return "1.0.0"


def dependency_inventory(destination, require_mpl_text=False):
    metadata = json.loads(run("cargo", "metadata", "--format-version=1", "--offline"))
    dependencies = sorted((p for p in metadata["packages"] if p["source"]), key=lambda p: (p["name"], p["version"]))
    uniffi_versions = {p["version"] for p in dependencies if p["name"].startswith("uniffi")}
    assert uniffi_versions == {"0.29.5"}, (
        f"Update exact UniFFI source/license references for this dependency resolution (found {sorted(uniffi_versions)})"
    )
    notices = [
        "Holm third-party dependency inventory",
        "",
        "Resolved Cargo graph (including build and target-specific dependencies).",
        "Original license files are preserved in ThirdPartyLicenses. This is not a license grant for Holm.",
        "UniFFI MPL-2.0 source, including version 0.29.5: https://github.com/mozilla/uniffi-rs/tree/v0.29.5",
        "Corresponding source archives: https://crates.io/crates/uniffi_core/0.29.5 and the exact crate versions below.",
        "Bundled SQLite source/copyright: https://sqlite.org/copyright.html",
        "",
    ]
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
        notices += [
            label + " — " + (package["license"] or "UNDECLARED"),
            source_url,
            package.get("repository") or "",
            "License files: " + (", ".join(p.name for p in files) or "see declared license and upstream source"),
            "",
        ]
        source_index.append({"name": package["name"], "version": package["version"], "license": package["license"], "source": source_url})

    mpl_vendored = False
    if any(package["license"] == "MPL-2.0" for package in dependencies):
        licenses_dir = destination / "ThirdPartyLicenses"
        licenses_dir.mkdir(parents=True, exist_ok=True)
        if VENDORED_MPL_TEXT.is_file():
            license_text = VENDORED_MPL_TEXT.read_bytes()
            assert b"Mozilla Public License Version 2.0" in license_text, (
                f"{VENDORED_MPL_TEXT} does not appear to contain the MPL-2.0 license text"
            )
            (licenses_dir / "UniFFI-MPL-2.0.txt").write_bytes(license_text)
            mpl_vendored = True
        elif require_mpl_text:
            raise SystemExit(
                f"ERROR: Missing vendored MPL-2.0 text at {VENDORED_MPL_TEXT.relative_to(ROOT)}. "
                "Add the official Mozilla Public License 2.0 text before a public release."
            )
        else:
            note = (
                "WARNING: packaging/licenses/UniFFI-MPL-2.0.txt is not present locally; "
                "no network fetch was performed.\n"
                "Before public binary distribution, place the verbatim MPL-2.0 license text at "
                "packaging/licenses/UniFFI-MPL-2.0.txt (see https://www.mozilla.org/en-US/MPL/2.0/ "
                "and https://github.com/mozilla/uniffi-rs/tree/v0.29.5).\n"
            )
            print(note.strip())
            (licenses_dir / "UniFFI-MPL-2.0-MISSING-NOTICE.txt").write_text(note, encoding="utf-8")

    third_party_md = ROOT / "THIRD_PARTY_LICENSES.md"
    if third_party_md.is_file():
        shutil.copyfile(third_party_md, destination / "THIRD_PARTY_LICENSES.md")
    (destination / "THIRD-PARTY-NOTICES.txt").write_text("\n".join(notices), encoding="utf-8")
    (destination / "dependency-inventory.json").write_text(json.dumps(source_index, indent=2) + "\n", encoding="utf-8")
    return mpl_vendored


def inspect_signature(app_path):
    run("codesign", "--verify", "--deep", "--strict", str(app_path))
    details = subprocess.run(["codesign", "-dvv", str(app_path)], capture_output=True, text=True, check=True).stderr
    is_adhoc = "Signature=adhoc" in details
    is_developer_id = ("Authority=Developer ID Application" in details) and (not is_adhoc)
    hardened_runtime = "flags=" in details and "(runtime)" in details
    return {
        "developer_id_signed": is_developer_id,
        "adhoc_signed": is_adhoc,
        "hardened_runtime": hardened_runtime,
    }


def resolve_notary_auth_args():
    keychain_profile = os.environ.get("APPLE_NOTARY_KEYCHAIN_PROFILE", "").strip()
    if keychain_profile:
        return ["--keychain-profile", keychain_profile], "keychain-profile"

    key_path = (os.environ.get("APPLE_API_KEY_PATH") or os.environ.get("APPLE_NOTARY_KEY_PATH") or "").strip()
    key_id = (os.environ.get("APPLE_API_KEY_ID") or os.environ.get("APPLE_NOTARY_KEY_ID") or "").strip()
    issuer = (os.environ.get("APPLE_API_ISSUER") or os.environ.get("APPLE_NOTARY_ISSUER_ID") or "").strip()
    if key_path and key_id and issuer:
        if not pathlib.Path(key_path).is_file():
            raise SystemExit(f"ERROR: Notary API key file not found at {key_path}")
        return ["--key", key_path, "--key-id", key_id, "--issuer", issuer], "asc-api-key"
    return [], None


def maybe_notarize_dmg(image, signing_identity, sig_info, require_notarize=False):
    if not sig_info["developer_id_signed"]:
        if require_notarize:
            raise SystemExit(
                "ERROR: --notarize was requested, but Holm.app is not signed with a Developer ID certificate. "
                "Set APPLE_SIGNING_IDENTITY and rebuild."
            )
        return False, None

    if signing_identity:
        print("==> Signing DMG with Developer ID identity...")
        subprocess.run(
            ["codesign", "--force", "--timestamp", "--sign", signing_identity, str(image)],
            cwd=ROOT,
            check=True,
        )

    auth_args, auth_mode = resolve_notary_auth_args()
    if not auth_args:
        if require_notarize:
            raise SystemExit(
                "ERROR: --notarize was requested, but neither APPLE_NOTARY_KEYCHAIN_PROFILE nor "
                "(APPLE_API_KEY_PATH, APPLE_API_KEY_ID, APPLE_API_ISSUER) is set."
            )
        print("==> Developer ID signed, but no notarytool credentials found; skipping notarization.")
        return False, None

    print(f"==> Submitting {image.name} to Apple notarytool ({auth_mode})...")
    subprocess.run(
        ["xcrun", "notarytool", "submit", str(image), *auth_args, "--wait"],
        cwd=ROOT,
        check=True,
    )
    print(f"==> Stapling notarization ticket to {image.name}...")
    subprocess.run(["xcrun", "stapler", "staple", str(image)], cwd=ROOT, check=True)
    subprocess.run(["xcrun", "stapler", "validate", str(image)], cwd=ROOT, check=True)
    return True, auth_mode


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", default=read_default_version())
    parser.add_argument("--skip-app-build", action="store_true", help="Use an already packaged build/Holm.app")
    parser.add_argument("--output-dir", default=None, help="Output directory for DMG/checksums (defaults to build/releases/<version>)")
    parser.add_argument("--notarize", action="store_true", help="Require Developer ID signing and notarytool notarization")
    parser.add_argument("--require-mpl-text", action="store_true", help="Fail if packaging/licenses/UniFFI-MPL-2.0.txt is missing")
    args = parser.parse_args()

    assert re.fullmatch(r"\d+\.\d+\.\d+", args.version), "Use the app's numeric semantic version"
    signing_identity = (os.environ.get("APPLE_SIGNING_IDENTITY") or os.environ.get("DEVELOPER_ID_APPLICATION") or "").strip()

    if not args.skip_app_build:
        env = os.environ.copy()
        env["HOLM_VERSION"] = args.version
        subprocess.run(["bash", "scripts/package-macos-app.sh", "--release"], cwd=ROOT, env=env, check=True)

    app = ROOT / "build/Holm.app"
    with (app / "Contents/Info.plist").open("rb") as file:
        info = plistlib.load(file)
    assert info["CFBundleShortVersionString"] == args.version, (
        f"App version ({info['CFBundleShortVersionString']}) must match DMG version ({args.version}); "
        "pass matching --version or rebuild with HOLM_VERSION."
    )
    architectures = run("lipo", "-archs", str(app / "Contents/MacOS/Holm")).decode().strip()
    assert architectures == "arm64", "This packager only advertises the verified arm64 target"

    gui_exec = app / "Contents/MacOS/Holm"
    bundled_cli = app / "Contents/Helpers/holm"
    assert bundled_cli.is_file() and os.access(bundled_cli, os.X_OK), (
        f"Missing executable bundled holm CLI at {bundled_cli}"
    )
    assert os.stat(bundled_cli).st_ino != os.stat(gui_exec).st_ino, (
        "Bundled holm CLI must be a distinct binary from Contents/MacOS/Holm"
    )
    cli_archs = run("lipo", "-archs", str(bundled_cli)).decode().strip()
    assert cli_archs == "arm64", f"Bundled holm CLI must be arm64 (got '{cli_archs}')"
    run("codesign", "--verify", "--strict", str(bundled_cli))
    cli_version_out = run(str(bundled_cli), "--version").decode().strip()
    assert args.version in cli_version_out, (
        f"Bundled holm CLI --version ({cli_version_out!r}) must contain DMG version ({args.version!r})"
    )

    sig_info = inspect_signature(app)
    output = pathlib.Path(args.output_dir).resolve() if args.output_dir else ROOT / "build/releases" / args.version
    stage = output / "stage"
    if stage.exists():
        shutil.rmtree(stage)
    stage.mkdir(parents=True)
    shutil.copytree(app, stage / "Holm.app", symlinks=True)
    (stage / "Applications").symlink_to("/Applications")

    mpl_vendored = dependency_inventory(stage, require_mpl_text=args.require_mpl_text)
    shutil.copyfile(ROOT / "Cargo.lock", stage / "Cargo.lock")

    # Write truthful install notice before creating the DMG.
    if sig_info["developer_id_signed"]:
        signing_en = (
            "Developer ID signed with hardened runtime. Notarization status is recorded in build-info.json "
            "and the GitHub Release notes."
        )
        signing_zh = "使用 Developer ID 与 hardened runtime 签名；公证状态见 build-info.json 与 Release 说明。"
    else:
        signing_en = "Ad hoc signed. Not Developer ID signed. Not notarized."
        signing_zh = "ad hoc 签名，非 Developer ID 签名，未公证。"

    (stage / "INSTALL.txt").write_text(
        f"Holm {args.version} — arm64 / macOS 15+\n"
        f"{signing_en}\n"
        "Licensed under the MIT License (Copyright (c) 2026 tony-sha).\n"
        "Drag Holm.app into Applications. On first launch, review the release installation notes for Gatekeeper.\n"
        "Source build instructions: https://github.com/tony-sha/holm/blob/main/docs/launch/INSTALL.md\n"
        f"Holm {args.version}（Apple 芯片 / macOS 15+）：{signing_zh}MIT 许可证。\n"
        "将 Holm.app 拖入 Applications；首次打开如遇 Gatekeeper 提示，请参阅 Release 安装说明。\n",
        encoding="utf-8",
    )

    image = output / f"Holm-{args.version}-macos-arm64.dmg"
    subprocess.run(
        [
            "hdiutil", "create", "-ov", "-volname", f"Holm {args.version}",
            "-srcfolder", str(stage), "-format", "UDZO", str(image),
        ],
        check=True,
    )

    notarized, notary_auth_mode = maybe_notarize_dmg(image, signing_identity, sig_info, require_notarize=args.notarize)

    digest = hashlib.sha256(image.read_bytes()).hexdigest()
    (output / "SHA256SUMS.txt").write_text(f"{digest}  {image.name}\n", encoding="utf-8")

    if notarized and sig_info["developer_id_signed"]:
        distribution_status = "notarized-release"
        signing_mode = "developer-id"
    elif sig_info["developer_id_signed"]:
        distribution_status = "developer-id-unnotarized"
        signing_mode = "developer-id"
    else:
        distribution_status = "private-rehearsal"
        signing_mode = "adhoc"

    inventory = {
        "version": args.version,
        "architecture": architectures,
        "git_commit": run("git", "rev-parse", "HEAD").decode().strip(),
        "dirty_worktree": bool(run("git", "status", "--porcelain")),
        "signing_mode": signing_mode,
        "developer_id_signed": sig_info["developer_id_signed"],
        "hardened_runtime": sig_info["hardened_runtime"],
        "notarized": notarized,
        "notary_auth_mode": notary_auth_mode,
        "uniffi_mpl_license_vendored": mpl_vendored,
        "license": "MIT",
        "distribution_status": distribution_status,
        "sha256": digest,
    }
    (output / "build-info.json").write_text(json.dumps(inventory, indent=2) + "\n", encoding="utf-8")

    display_path = image.relative_to(ROOT) if image.is_relative_to(ROOT) else image
    print(f"Created {display_path}; verify with shasum -a 256 -c SHA256SUMS.txt")
    print(
        f"Signing: {signing_mode} | Hardened runtime: {sig_info['hardened_runtime']} | "
        f"Notarized: {notarized} | Status: {distribution_status}"
    )
    print("Note: site/release.json was NOT modified; update it only in an explicit release PR.")


if __name__ == "__main__":
    main()
