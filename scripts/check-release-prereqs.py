#!/usr/bin/env python3
"""Pre-release verification checklist for Holm distribution artifacts and config.

Never prints secret values or mutates repository files.
Use `--strict` to fail if optional signing credentials or vendored MPL-2.0 text are missing.
"""
import argparse
import json
import os
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]

SCAN_PATHS = [
    "scripts/package-macos-app.sh",
    "scripts/package-macos-dmg.py",
    "scripts/render-homebrew-cask.py",
    "scripts/archive-ios-testflight.sh",
    "scripts/check-release-prereqs.py",
    "docs/launch/RELEASE_SIGNING.md",
    "packaging",
    "apple/HolmApp/iOS/PrivacyInfo.xcprivacy",
    "android/app/build.gradle.kts",
    "android/app/proguard-rules.pro",
    "fastlane/metadata/android",
    "THIRD_PARTY_LICENSES.md",
    ".github/workflows/android-ci.yml",
]

SECRET_PATTERNS = {
    "private-key": re.compile(rb"-----BEGIN (?:RSA |EC |OPENSSH |ENCRYPTED )?PRIVATE KEY-----"),
    "credential-token": re.compile(rb"\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{40,}|AKIA[A-Z0-9]{16}|sk-(?:proj-)?[A-Za-z0-9_-]{24,})\b"),
    "personal-machine-path": re.compile(rb"(?:/Users/[A-Za-z0-9._-]+/|/home/[A-Za-z0-9._-]+/)"),
    "internal-host": re.compile(rb"\b(?:[\w-]+\.)*(?:bytedance\.(?:net|com)|byted\.org|byteintl\.(?:net|com)|feishu\.cn|larkoffice\.com)\b"),
    "real-signing-identity": re.compile(rb"(?:Developer ID Application|Apple Development|Apple Distribution):[^\r\n<]+"),
}


def run_check(label, cmd):
    result = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)
    ok = result.returncode == 0
    status = "OK" if ok else "FAIL"
    print(f"[{status}] {label}")
    if not ok:
        if result.stdout.strip():
            print(result.stdout.strip())
        if result.stderr.strip():
            print(result.stderr.strip())
    return ok


def iter_files():
    for rel in SCAN_PATHS:
        target = ROOT / rel
        if target.is_file():
            yield target
        elif target.is_dir():
            for child in sorted(target.rglob("*")):
                if child.is_file():
                    yield child


def scan_hygiene():
    issues = []
    for path in iter_files():
        rel = path.relative_to(ROOT).as_posix()
        data = path.read_bytes()
        for name, pattern in SECRET_PATTERNS.items():
            if rel == "scripts/check-release-prereqs.py" and name == "personal-machine-path":
                continue
            if pattern.search(data):
                issues.append(f"{rel}: matched {name}")
    if issues:
        print("[FAIL] Hygiene scan:")
        for issue in issues:
            print(f"  - {issue}")
        return False
    print("[OK] Hygiene scan (0 secrets, 0 personal paths, 0 internal hosts, 0 signing identities)")
    return True


def check_env_presence(label, keys):
    present = [key for key in keys if os.environ.get(key, "").strip()]
    missing = [key for key in keys if not os.environ.get(key, "").strip()]
    if not missing:
        print(f"[OK] {label}: configured ({', '.join(present)})")
        return True
    print(f"[INFO] {label}: missing {', '.join(missing)}")
    return False


def check_readme_version_sync():
    release_path = ROOT / "site/release.json"
    if not release_path.is_file():
        print("[FAIL] README version sync: missing site/release.json")
        return False
    version = json.loads(release_path.read_text(encoding="utf-8")).get("version", "").strip()
    if not version:
        print("[FAIL] README version sync: empty version in site/release.json")
        return False

    issues = []
    specs = [
        ("README.md", f"- **v{version} ", "*(Current)*"),
        ("README.zh-CN.md", f"- **v{version}：", "*（当前版本）*"),
    ]
    server_json_ver_re = re.compile(r"server\.json[^\r\n]*?\bv(\d+\.\d+\.\d+)\b")

    for rel, expected_prefix, marker in specs:
        path = ROOT / rel
        if not path.is_file():
            issues.append(f"{rel}: file missing")
            continue
        text = path.read_text(encoding="utf-8")
        badge = f"Release-v{version}-"
        if badge not in text:
            issues.append(f"{rel}: missing badge {badge}")
        marker_lines = [line for line in text.splitlines() if marker in line]
        if not marker_lines:
            issues.append(f"{rel}: missing {marker} entry for v{version}")
        for line in marker_lines:
            if not line.startswith(expected_prefix):
                issues.append(f"{rel}: stale {marker} entry: {line.strip()}")
        for line_no, line in enumerate(text.splitlines(), 1):
            for match in server_json_ver_re.finditer(line):
                found_ver = match.group(1)
                if found_ver != version:
                    issues.append(
                        f"{rel}:{line_no}: stale server.json version v{found_ver} (expected v{version})"
                    )

    if issues:
        print("[FAIL] README version sync:")
        for issue in issues:
            print(f"  - {issue}")
        return False
    print(f"[OK] README version sync (v{version})")
    return True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--strict", action="store_true", help="Fail if signing env vars or vendored MPL-2.0 text are absent")
    args = parser.parse_args()

    ok = True
    ok &= run_check("Shell syntax: scripts/package-macos-app.sh", ["bash", "-n", "scripts/package-macos-app.sh"])
    ok &= run_check("Shell syntax: scripts/archive-ios-testflight.sh", ["bash", "-n", "scripts/archive-ios-testflight.sh"])
    ok &= run_check("Homebrew Cask drift check", [sys.executable, "scripts/render-homebrew-cask.py", "--check"])

    if subprocess.run(["which", "plutil"], capture_output=True).returncode == 0:
        ok &= run_check("iOS PrivacyInfo plist lint", ["plutil", "-lint", "apple/HolmApp/iOS/PrivacyInfo.xcprivacy"])
        ok &= run_check("iOS ExportOptions plist lint", ["plutil", "-lint", "packaging/ios/ExportOptions-AppStore.plist"])
    else:
        print("[INFO] plutil not available on this OS; skipped plist lint")

    for req_file in [
        "THIRD_PARTY_LICENSES.md",
        "fastlane/metadata/android/en-US/title.txt",
        "fastlane/metadata/android/en-US/short_description.txt",
        "fastlane/metadata/android/en-US/full_description.txt",
        "fastlane/metadata/android/zh-CN/title.txt",
        "fastlane/metadata/android/zh-CN/short_description.txt",
        "fastlane/metadata/android/zh-CN/full_description.txt",
    ]:
        exists = (ROOT / req_file).is_file()
        print(f"[{'OK' if exists else 'FAIL'}] Required file: {req_file}")
        ok &= exists

    # Warn if short descriptions exceed F-Droid / Play 80-char guideline.
    for lang in ("en-US", "zh-CN"):
        short_path = ROOT / f"fastlane/metadata/android/{lang}/short_description.txt"
        if short_path.is_file():
            length = len(short_path.read_text(encoding="utf-8").strip())
            if length > 80:
                print(f"[FAIL] {short_path.relative_to(ROOT)} exceeds 80 characters ({length})")
                ok = False
            else:
                print(f"[OK] {short_path.relative_to(ROOT)} length: {length}/80")

    ok &= scan_hygiene()
    ok &= check_readme_version_sync()

    mac_sign_ok = bool((os.environ.get("APPLE_SIGNING_IDENTITY") or os.environ.get("DEVELOPER_ID_APPLICATION") or "").strip())
    print(f"[{'OK' if mac_sign_ok else 'INFO'}] macOS Developer ID identity: {'configured' if mac_sign_ok else 'not set (will fall back to ad-hoc)'}")
    notary_ok = bool(os.environ.get("APPLE_NOTARY_KEYCHAIN_PROFILE", "").strip()) or all(
        os.environ.get(k, "").strip() for k in ("APPLE_API_KEY_PATH", "APPLE_API_KEY_ID", "APPLE_API_ISSUER")
    )
    print(f"[{'OK' if notary_ok else 'INFO'}] macOS notarytool credentials: {'configured' if notary_ok else 'not set (notarization skipped)'}")
    android_sign_ok = check_env_presence(
        "Android release keystore env",
        [
            "HOLM_ANDROID_KEYSTORE_PATH",
            "HOLM_ANDROID_KEYSTORE_PASSWORD",
            "HOLM_ANDROID_KEY_ALIAS",
            "HOLM_ANDROID_KEY_PASSWORD",
        ],
    )
    mpl_ok = (ROOT / "packaging/licenses/UniFFI-MPL-2.0.txt").is_file()
    print(f"[{'OK' if mpl_ok else 'INFO'}] Vendored UniFFI MPL-2.0 text: {'present' if mpl_ok else 'not vendored yet'}")

    if args.strict:
        ok &= mac_sign_ok and notary_ok and android_sign_ok and mpl_ok

    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
