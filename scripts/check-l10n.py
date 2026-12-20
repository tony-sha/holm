#!/usr/bin/env python3
"""Static localization check for Holm Apple targets and String Catalogs.

Checks:
1. Validates all `*.xcstrings` catalogs (`sourceLanguage`, `version`, `en` + `zh-Hans`
   coverage, non-empty values, and printf format-specifier parity). Catalog errors
   always exit non-zero.
2. Scans `apple/HolmKit/Sources/HolmKit` and `apple/HolmApp` for unexempted hardcoded
   CJK string literals outside comments and documented allowlisted files.

By default, hardcoded CJK findings are reported as warnings (exit 0) so the check can
gate catalog integrity immediately while remaining UI files migrate to `HolmKitL10n` /
`HolmAppL10n`. Pass `--strict` to fail on any unexempted hardcoded literal.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
from pathlib import Path
from typing import Dict, List, Tuple

ROOT = Path(__file__).resolve().parent.parent

SCAN_ROOTS = [
    ROOT / "apple" / "HolmKit" / "Sources" / "HolmKit",
    ROOT / "apple" / "HolmApp",
]

CATALOG_PATHS = [
    ROOT / "apple" / "HolmKit" / "Sources" / "HolmKit" / "Resources" / "Localizable.xcstrings",
    ROOT / "apple" / "HolmApp" / "Resources" / "Localizable.xcstrings",
    ROOT / "apple" / "HolmApp" / "Resources" / "InfoPlist.xcstrings",
]

REQUIRED_LOCALES = ("en", "zh-Hans")

# Files intentionally exempt from hardcoded CJK checks (mirrors Design v2 §5.1).
ALLOWLISTED_FILENAMES = {
    "DemoScriptedLlmClient.swift",
    "SeedLocalizationOverlay.swift",
    "PreviewMockEngineClient.swift",
    "MockHolmSyncEngineClient.swift",
}

ALLOWLISTED_INLINE_LITERALS = {
    "简体中文",  # Self-describing language picker label
}

CJK_RE = re.compile(r"[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff]")
STRING_LITERAL_RE = re.compile(r'"(?:\\.|[^"\\])*"')
FORMAT_TOKEN_RE = re.compile(r"%(?:\d+\$)?(?:lld|ld|llu|lu|d|u|f|@)")
IGNORE_MARKER = "l10n-ignore"


def format_tokens(text: str) -> List[str]:
    return sorted(FORMAT_TOKEN_RE.findall(text))


def strip_line_comments(line: str, in_block_comment: bool) -> Tuple[str, bool]:
    """Removes `//` and `/* ... */` comments while respecting string literals."""
    out: List[str] = []
    i = 0
    n = len(line)
    in_string = False
    while i < n:
        ch = line[i]
        nxt = line[i + 1] if i + 1 < n else ""
        if in_block_comment:
            if ch == "*" and nxt == "/":
                in_block_comment = False
                i += 2
            else:
                i += 1
            continue
        if in_string:
            out.append(ch)
            if ch == "\\" and i + 1 < n:
                out.append(nxt)
                i += 2
                continue
            if ch == '"':
                in_string = False
            i += 1
            continue
        if ch == "/" and nxt == "/":
            break
        if ch == "/" and nxt == "*":
            in_block_comment = True
            i += 2
            continue
        if ch == '"':
            in_string = True
        out.append(ch)
        i += 1
    return "".join(out), in_block_comment


def validate_catalogs(paths: List[Path]) -> List[str]:
    errors: List[str] = []
    for path in paths:
        rel = path.relative_to(ROOT) if path.is_relative_to(ROOT) else path
        if not path.exists():
            errors.append(f"{rel}: missing catalog file")
            continue
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
        except Exception as exc:
            errors.append(f"{rel}: invalid JSON ({exc})")
            continue

        if data.get("sourceLanguage") != "en":
            errors.append(f"{rel}: sourceLanguage must be 'en', got {data.get('sourceLanguage')!r}")
        if data.get("version") != "1.0":
            errors.append(f"{rel}: version must be '1.0', got {data.get('version')!r}")

        strings = data.get("strings")
        if not isinstance(strings, dict) or not strings:
            errors.append(f"{rel}: 'strings' must be a non-empty object")
            continue

        for key, entry in sorted(strings.items()):
            if not isinstance(entry, dict):
                errors.append(f"{rel} [{key}]: entry must be an object")
                continue
            locs = entry.get("localizations")
            if not isinstance(locs, dict):
                errors.append(f"{rel} [{key}]: missing 'localizations'")
                continue
            values: Dict[str, str] = {}
            for locale in REQUIRED_LOCALES:
                loc_obj = locs.get(locale)
                if not isinstance(loc_obj, dict):
                    errors.append(f"{rel} [{key}]: missing locale '{locale}'")
                    continue
                unit = loc_obj.get("stringUnit")
                if not isinstance(unit, dict):
                    errors.append(f"{rel} [{key}]: locale '{locale}' missing 'stringUnit'")
                    continue
                value = unit.get("value")
                if not isinstance(value, str) or value == "":
                    errors.append(f"{rel} [{key}]: locale '{locale}' has empty value")
                    continue
                values[locale] = value
            if "en" in values and "zh-Hans" in values:
                en_tokens = format_tokens(values["en"])
                zh_tokens = format_tokens(values["zh-Hans"])
                if en_tokens != zh_tokens:
                    errors.append(
                        f"{rel} [{key}]: format token mismatch en={en_tokens} zh-Hans={zh_tokens}"
                    )
    return errors


def is_allowlisted_path(path: Path) -> bool:
    if path.name in ALLOWLISTED_FILENAMES:
        return True
    if path.name.endswith("Tests.swift"):
        return True
    parts = set(path.parts)
    if "Tests" in parts:
        return True
    return False


def scan_file(path: Path) -> List[Dict[str, object]]:
    if is_allowlisted_path(path):
        return []
    rel = str(path.relative_to(ROOT)) if path.is_relative_to(ROOT) else str(path)
    findings: List[Dict[str, object]] = []
    in_block_comment = False
    for line_no, raw_line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        code, in_block_comment = strip_line_comments(raw_line, in_block_comment)
        if IGNORE_MARKER in raw_line:
            continue
        if "HolmKitL10n.pick(" in code or "zhHans:" in code:
            continue
        for match in STRING_LITERAL_RE.finditer(code):
            literal = match.group(0)
            inner = literal[1:-1]
            if inner in ALLOWLISTED_INLINE_LITERALS:
                continue
            if CJK_RE.search(inner):
                findings.append(
                    {
                        "file": rel,
                        "line": line_no,
                        "literal": literal,
                    }
                )
    return findings


def collect_swift_files(explicit_files: List[str] | None) -> List[Path]:
    if explicit_files:
        result: List[Path] = []
        for raw in explicit_files:
            p = Path(raw)
            if not p.is_absolute():
                p = ROOT / p
            if p.exists() and p.suffix == ".swift":
                result.append(p)
        return sorted(result)

    files: List[Path] = []
    for root in SCAN_ROOTS:
        if not root.exists():
            continue
        for dirpath, _, filenames in os.walk(root):
            for name in sorted(filenames):
                if name.endswith(".swift"):
                    files.append(Path(dirpath) / name)
    return sorted(files)


def main() -> int:
    parser = argparse.ArgumentParser(description="Validate Holm String Catalogs and scan hardcoded CJK copy.")
    parser.add_argument("--strict", action="store_true", help="Fail if any unexempted hardcoded CJK literal is found.")
    parser.add_argument("--json", action="store_true", help="Emit JSON output.")
    parser.add_argument("--files", nargs="*", help="Optional subset of Swift files to scan.")
    args = parser.parse_args()

    catalog_errors = validate_catalogs(CATALOG_PATHS)
    swift_files = collect_swift_files(args.files)
    findings: List[Dict[str, object]] = []
    for path in swift_files:
        findings.extend(scan_file(path))

    by_file: Dict[str, int] = {}
    for item in findings:
        f = str(item["file"])
        by_file[f] = by_file.get(f, 0) + 1

    if args.json:
        print(
            json.dumps(
                {
                    "catalog_errors": catalog_errors,
                    "catalog_count": len(CATALOG_PATHS),
                    "finding_count": len(findings),
                    "files_with_findings": len(by_file),
                    "summary_by_file": by_file,
                    "findings": findings,
                },
                ensure_ascii=False,
                indent=2,
            )
        )
    else:
        if catalog_errors:
            print(f"[FAIL] String Catalog errors ({len(catalog_errors)}):")
            for err in catalog_errors:
                print(f"  - {err}")
        else:
            print(f"[OK] Validated {len(CATALOG_PATHS)} String Catalogs (en + zh-Hans, format parity clean).")

        if findings:
            level = "FAIL" if args.strict else "WARN"
            print(f"[{level}] Found {len(findings)} unexempted hardcoded CJK literal(s) in {len(by_file)} file(s):")
            for file_path, count in sorted(by_file.items()):
                print(f"  - {file_path}: {count}")
        else:
            print("[OK] Zero unexempted hardcoded CJK literals found.")

    if catalog_errors:
        return 1
    if args.strict and findings:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
