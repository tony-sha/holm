#!/usr/bin/env python3
"""Regression gate for the macOS microphone / speech-recognition usage strings.

Item 105: the SwiftPM packaging path in ``scripts/package-macos-app.sh`` generated
``build/Holm.app/Contents/Info.plist`` inline and omitted every
``*UsageDescription`` key.  When the app requested speech recognition, macOS TCC
terminated the process with EX_CRASH/SIGABRT ("must contain an
NSSpeechRecognitionUsageDescription key ...").

This module locks the fix at three layers so the regression cannot silently return:

1. The checked-in Xcode plists (``Info-macOS.plist`` / ``Info-iOS.plist``) declare
   both keys with non-empty, identical English copy.
2. The inline heredoc in ``scripts/package-macos-app.sh`` renders the same keys and
   the same copy (parsed as a plist after substituting the version variables).
3. A real packaged artifact (``build/Holm.app/Contents/Info.plist`` by default, or
   ``$HOLM_APP_INFO_PLIST``) contains both keys with non-empty string values.  This
   layer is skipped when no artifact exists; run ``./scripts/package-macos-app.sh
   --release`` first to exercise it.

Run directly (no pytest required):

    python3 -I tests/packaging/test_macos_permission_descriptions.py

Or under pytest:

    pytest tests/packaging/test_macos_permission_descriptions.py
"""

from __future__ import annotations

import os
import plistlib
import re
import subprocess
import sys
from pathlib import Path

try:  # pytest is optional: the module also runs standalone via ``python3 -I``.
    import pytest
except ImportError:  # pragma: no cover
    pytest = None

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[1]

MACOS_PLIST = REPO_ROOT / "apple" / "HolmApp" / "Resources" / "Info-macOS.plist"
IOS_PLIST = REPO_ROOT / "apple" / "HolmApp" / "Resources" / "Info-iOS.plist"
PACKAGE_SCRIPT = REPO_ROOT / "scripts" / "package-macos-app.sh"
DEFAULT_ARTIFACT_PLIST = REPO_ROOT / "build" / "Holm.app" / "Contents" / "Info.plist"

REQUIRED_KEYS = (
    "NSMicrophoneUsageDescription",
    "NSSpeechRecognitionUsageDescription",
)

# Usage copy must describe user-initiated privacy-sensitive use and must never
# carry machine paths or internal infrastructure identifiers.
FORBIDDEN_TOKENS = (
    "/Users/",
    "bytedance",
    "byted.org",
    "byteintl",
    "feishu.cn",
    "larkoffice.com",
)


class ArtifactMissing(Exception):
    """Raised internally when the packaged artifact has not been built yet."""


def _skip_or_missing(message: str) -> None:
    if pytest is not None:
        pytest.skip(message)
    raise ArtifactMissing(message)


def _load_plist(path: Path) -> dict:
    with path.open("rb") as handle:
        data = plistlib.load(handle)
    if not isinstance(data, dict):
        raise AssertionError(f"{path}: top-level plist object is not a dict")
    return data


def _assert_nonempty_strings(info: dict, source: str) -> None:
    for key in REQUIRED_KEYS:
        value = info.get(key)
        assert isinstance(value, str), (
            f"{source}: {key} must be a string, got {type(value).__name__}"
        )
        assert value.strip(), f"{source}: {key} must be non-empty"
        assert len(value.strip()) >= 20, (
            f"{source}: {key} copy is too short to be meaningful"
        )
        lowered = value.lower()
        for token in FORBIDDEN_TOKENS:
            assert token not in lowered, (
                f"{source}: {key} contains forbidden token {token!r}"
            )


def _render_package_template() -> dict:
    """Extract and render the inline Info.plist heredoc from the packaging script."""
    script = PACKAGE_SCRIPT.read_text(encoding="utf-8")
    match = re.search(
        r'cat > "\$CONTENTS_DIR/Info\.plist" <<EOF\n(.*?)\nEOF\n',
        script,
        re.DOTALL,
    )
    assert match, (
        "scripts/package-macos-app.sh: could not find inline Info.plist heredoc"
    )
    template = match.group(1)
    variables = {
        "APP_VERSION": "1.2.3",
        "APP_BUILD": "42",
    }
    rendered = re.sub(
        r"\$\{([A-Za-z_][A-Za-z0-9_]*)\}",
        lambda m: variables.get(m.group(1), "0"),
        template,
    )
    return plistlib.loads(rendered.encode("utf-8"))


def test_source_plists_declare_nonempty_keys() -> None:
    for path in (MACOS_PLIST, IOS_PLIST):
        assert path.is_file(), f"missing source plist: {path}"
        _assert_nonempty_strings(_load_plist(path), path.name)


def test_source_plists_share_identical_usage_copy() -> None:
    macos = _load_plist(MACOS_PLIST)
    ios = _load_plist(IOS_PLIST)
    for key in REQUIRED_KEYS:
        assert macos[key] == ios[key], (
            f"{key} differs between Info-macOS.plist and Info-iOS.plist: "
            f"{macos[key]!r} vs {ios[key]!r}"
        )


def test_packaging_script_template_matches_source_copy() -> None:
    template_info = _render_package_template()
    _assert_nonempty_strings(template_info, "package-macos-app.sh heredoc")
    macos = _load_plist(MACOS_PLIST)
    for key in REQUIRED_KEYS:
        assert template_info[key] == macos[key], (
            f"{key} in packaging script must match {MACOS_PLIST.name} "
            f"({template_info[key]!r} vs {macos[key]!r})"
        )


def test_packaging_script_has_runtime_validation_gate() -> None:
    script = PACKAGE_SCRIPT.read_text(encoding="utf-8")
    assert "NSMicrophoneUsageDescription" in script
    assert "NSSpeechRecognitionUsageDescription" in script
    # The post-generation gate must fail the package if a key is missing/empty.
    assert "must contain non-empty string values" in script


def _artifact_path() -> Path:
    override = os.environ.get("HOLM_APP_INFO_PLIST", "").strip()
    return Path(override) if override else DEFAULT_ARTIFACT_PLIST


def test_packaged_artifact_info_plist_has_keys() -> None:
    artifact = _artifact_path()
    if not artifact.is_file():
        _skip_or_missing(f"packaged artifact not built yet: {artifact}")
    info = _load_plist(artifact)
    _assert_nonempty_strings(info, str(artifact))


def test_packaged_artifact_plutil_lint() -> None:
    artifact = _artifact_path()
    if not artifact.is_file():
        _skip_or_missing(f"packaged artifact not built yet: {artifact}")
    if subprocess.run(["which", "plutil"], capture_output=True).returncode != 0:
        _skip_or_missing("plutil not available on this host")
    result = subprocess.run(
        ["plutil", "-lint", str(artifact)], capture_output=True, text=True
    )
    assert result.returncode == 0, (
        f"plutil -lint failed: {result.stdout}{result.stderr}"
    )


CHECKS = [
    test_source_plists_declare_nonempty_keys,
    test_source_plists_share_identical_usage_copy,
    test_packaging_script_template_matches_source_copy,
    test_packaging_script_has_runtime_validation_gate,
    test_packaged_artifact_info_plist_has_keys,
    test_packaged_artifact_plutil_lint,
]


def main() -> int:
    failed = 0
    for check in CHECKS:
        try:
            check()
        except ArtifactMissing as exc:
            print(f"SKIP {check.__name__} ({exc})")
        except AssertionError as exc:
            failed += 1
            print(f"FAIL {check.__name__}: {exc}")
        except Exception as exc:  # noqa: BLE001 - report and fail the gate
            failed += 1
            print(f"ERROR {check.__name__}: {type(exc).__name__}: {exc}")
        else:
            print(f"PASS {check.__name__}")
    if failed:
        print(f"\n{failed} check(s) failed.")
        return 1
    print("\nAll macOS permission plist regression checks passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
