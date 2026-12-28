#!/usr/bin/env python3
"""Scan user-visible UI strings in Apple & Android v0.6.0 UI layers for engineering jargon.

Exits non-zero if any banned internal term appears inside a user-facing string literal
(SwiftUI Text/Label/Button/navigationTitle/accessibilityLabel, Compose Text/contentDescription,
or Android strings.xml / Apple Localizable.xcstrings values).
"""

from __future__ import annotations

import json
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# Engineering jargon that must never leak into user-facing UI labels/copy.
BANNED_TERMS = [
    r"\bIR\s*v?1\.0\b",
    r"\bSQLite\b",
    r"\bUniFFI\b",
    r"\bGate\s*[1-4]\b",
    r"\bPatchOp\b",
    r"\bPatchBundle\b",
    r"\bFlatResolvedNode\b",
    r"\bFlatNodeKind\b",
    r"\bFfi[A-Z][A-Za-z0-9_]+\b",
    r"\bdry_run_preview\b",
    r"\bui_meta_json\b",
    r"\bwidget_json\b",
    r"\btone_expr\b",
    r"\bcross_filter_key\b",
    r"\battachment_id\b",
    r"\bcover_attachment_id\b",
    r"\brecord_id\b",
    r"\bisland_id\b",
    r"\broutine_id\b",
    r"\bpreview_id\b",
    r"\bschema_rev\b",
    r"\boplog\b",
    r"\bEXIF\b",
    r"\bFNV-1a\b",
    r"\bImagePlayground\b",
    r"\bCoreMotion\b",
    r"\bTimelineView\b",
    r"\bMicroAtoms\b",
    r"\bViewLens\b",
    r"\bVisualPlot\b",
    r"\bPebbleJar\b",
    r"\bLivingDiorama\b",
    r"\bLiveVector\b",
    r"\bMoodboard\b",
    r"\bNativeSketch\b",
    r"\bHolmCore\b",
    r"\bWS-[A-F]\b",
    r"旗舰",
    r"(?i)\bflagship\b",
    r"精选推荐",
    r"(?i)\bfeatured\s+1\.0\b",
    r"例行简报",
    r"(?i)\broutine\s+briefings?\b",
    r"模型与渠道",
    r"(?i)\bmodels\s*&\s*providers\b",
    r"(?i)\bmagpie\b",
]
COMPILED_RE = [re.compile(p) for p in BANNED_TERMS]

UI_PATHS = [
    ROOT / "apple/HolmKit/Sources/HolmKit/Agent/MiniWidgetBubbleView.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/Agent/RoutineInboxView.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/TodaySpace/TodaySpaceView.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/Primitives/PebbleJarView.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/Primitives/LiveVectorView.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/Primitives/LivingDioramaView.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/Primitives/MoodboardView.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/Primitives/NativeSketchView.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/Primitives/ViewLensView.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/Primitives/VisualPlotView.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/Primitives/ArchetypeLayoutView.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/Media/LocalVisualGenerator.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/Agent/AgentTalkBarView.swift",
    ROOT / "apple/HolmApp/Shared/HolmHubView.swift",
    ROOT / "apple/HolmApp/Shared/HolmApp.swift",
    ROOT / "apple/HolmApp/macOS/HolmMacRootView.swift",
    ROOT / "apple/HolmApp/macOS/McpQuickstartWelcomeCard.swift",
    ROOT / "apple/HolmApp/macOS/RecentDecisionsView.swift",
    ROOT / "apple/HolmApp/iOS/HolmIOSRootView.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/ModelHub/ModelHubSettingsView.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/ModelHub/ModelQuickSwitcher.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/DesignSystem/CommandPaletteMatcher.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/Bridge/LlmHttpClient.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/Bridge/OpenAICompatibleClient.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/Bridge/ModelHubCoreClient.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/ThemeStudio/ThemeStudioView.swift",
    ROOT / "android/app/src/main/java/app/holm/agent/MiniWidgetBubble.kt",
    ROOT / "android/app/src/main/java/app/holm/agent/RoutineInbox.kt",
    ROOT / "android/app/src/main/java/app/holm/today/TodaySpaceScreen.kt",
    ROOT / "android/app/src/main/java/app/holm/primitives/PebbleJar.kt",
    ROOT / "android/app/src/main/java/app/holm/primitives/LiveVector.kt",
    ROOT / "android/app/src/main/java/app/holm/primitives/LivingDiorama.kt",
    ROOT / "android/app/src/main/java/app/holm/primitives/Moodboard.kt",
    ROOT / "android/app/src/main/java/app/holm/primitives/NativeSketch.kt",
    ROOT / "android/app/src/main/java/app/holm/primitives/ViewLens.kt",
    ROOT / "android/app/src/main/java/app/holm/primitives/VisualPlot.kt",
    ROOT / "android/app/src/main/java/app/holm/primitives/ArchetypeLayout.kt",
    ROOT / "android/app/src/main/java/app/holm/media/LocalVisualGenerator.kt",
    ROOT / "android/app/src/main/java/app/holm/agent/AgentTalkBar.kt",
    ROOT / "android/app/src/main/java/app/holm/ui/HolmRootApp.kt",
    ROOT / "android/app/src/main/java/app/holm/modelhub/ModelSettingsSheet.kt",
    ROOT / "apple/HolmKit/Sources/HolmKit/Shaper/ShaperOverlayView.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/Shaper/MemoryStatusCapsule.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/Mcp/McpDecisionPanelView.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/Mcp/McpDecisionPanelModels.swift",
    ROOT / "apple/HolmKit/Sources/HolmKit/Mcp/McpDecisionPanelCoordinator.swift",
    ROOT / "android/app/src/main/java/app/holm/shaper/ShaperSheet.kt",
    ROOT / "android/app/src/main/java/app/holm/theme/ThemeStudioSheet.kt",
]

UI_CALL_STRING_RE = re.compile(
    r'(?:Text|Button|Label|navigationTitle|accessibilityLabel|contentDescription|placeholder|title|message)\s*'
    r'(?:\(|=)\s*'
    r'(?:[^"\n]{0,40}?"([^"\\]*(?:\\.[^"\\]*)*)")'
)


def check_text(source: str, text: str, findings: list[str]) -> None:
    for rx in COMPILED_RE:
        m = rx.search(text)
        if m:
            findings.append(f"{source}: banned jargon {m.group(0)!r} in {text!r}")


def scan_code_file(path: Path, findings: list[str]) -> None:
    if not path.is_file():
        return
    for lineno, line in enumerate(path.read_text(encoding="utf-8").splitlines(), start=1):
        stripped = line.lstrip()
        if stripped.startswith("//") or stripped.startswith("/*") or stripped.startswith("*"):
            continue
        for m in UI_CALL_STRING_RE.finditer(line):
            lit = m.group(1)
            # Ignore interpolation-only or identifier-like strings with no spaces/CJK that look like keys.
            if not lit.strip():
                continue
            check_text(f"{path.relative_to(ROOT)}:{lineno}", lit, findings)


def scan_strings_xml(path: Path, findings: list[str]) -> None:
    if not path.is_file():
        return
    tree = ET.parse(path)
    for elem in tree.getroot().findall("string"):
        if elem.text:
            check_text(f"{path.relative_to(ROOT)}#{elem.attrib.get('name', '?')}", elem.text, findings)


def scan_xcstrings(path: Path, findings: list[str]) -> None:
    if not path.is_file():
        return
    data = json.loads(path.read_text(encoding="utf-8"))
    for key, entry in data.get("strings", {}).items():
        for lang, loc in entry.get("localizations", {}).items():
            val = loc.get("stringUnit", {}).get("value")
            if isinstance(val, str):
                check_text(f"{path.relative_to(ROOT)}[{lang}:{key}]", val, findings)


def main() -> int:
    findings: list[str] = []
    for p in UI_PATHS:
        scan_code_file(p, findings)
    for xml in [
        ROOT / "android/app/src/main/res/values/strings.xml",
        ROOT / "android/app/src/main/res/values-zh-rCN/strings.xml",
    ]:
        scan_strings_xml(xml, findings)
    for xc in [
        ROOT / "apple/HolmKit/Sources/HolmKit/Resources/Localizable.xcstrings",
        ROOT / "apple/HolmApp/Resources/Localizable.xcstrings",
    ]:
        scan_xcstrings(xc, findings)

    if findings:
        print(f"[FAIL] Found {len(findings)} jargon hit(s) in user-visible UI strings:", file=sys.stderr)
        for item in findings:
            print(f"  - {item}", file=sys.stderr)
        return 1

    print(f"[OK] Jargon scan clean across {len(UI_PATHS)} UI files, 2 strings.xml, and 2 Localizable.xcstrings.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
