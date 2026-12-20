#!/usr/bin/env python3
"""Generate apple/Holm.xcodeproj/project.pbxproj (pure standard library, no xcodegen).

The project uses Xcode 16+ `PBXFileSystemSynchronizedRootGroup` (objectVersion 77), so adding or
removing source files under apple/HolmApp/ never requires touching the project file again.

Layout produced
  * target `Holm`     - iOS 18+ app   (iphoneos / iphonesimulator)
  * target `HolmMac`  - macOS 15+ app (macosx), PRODUCT_NAME is also "Holm"
  * both depend on the local Swift package at apple/Package.swift (product `HolmKit`), which
    statically links HolmCore.xcframework and bundles the seed resources (HolmKit_HolmKit.bundle)
  * build settings come from apple/Config/Base.xcconfig, which `#include?`s the gitignored
    apple/Config/LocalSigning.xcconfig. No team id or personal data lives in the project file.

Usage:
  python3 scripts/gen_xcodeproj.py            # (re)write apple/Holm.xcodeproj/project.pbxproj
  python3 scripts/gen_xcodeproj.py --check    # exit 1 if the committed file differs from the output
  python3 scripts/gen_xcodeproj.py --output F # write elsewhere
"""

from __future__ import annotations

import argparse
import hashlib
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_OUTPUT = ROOT / "apple" / "Holm.xcodeproj" / "project.pbxproj"


def oid(label: str) -> str:
    """Deterministic 24-hex-digit object id derived from a stable label."""
    return hashlib.sha1(f"holm-xcodeproj:{label}".encode()).hexdigest()[:24].upper()


def q(value: str) -> str:
    """Quote a pbxproj string when needed."""
    if value == "":
        return '""'
    safe = all(c.isalnum() or c in "._/" for c in value)
    if safe:
        return value
    escaped = value.replace("\\", "\\\\").replace('"', '\\"')
    return f'"{escaped}"'


def settings_block(settings: dict[str, object], indent: int) -> str:
    pad = "\t" * indent
    lines = []
    for key in sorted(settings):
        val = settings[key]
        if isinstance(val, list):
            lines.append(f"{pad}{q(key)} = (")
            for item in val:
                lines.append(f"{pad}\t{q(item)},")
            lines.append(f"{pad});")
        else:
            lines.append(f"{pad}{q(key)} = {q(str(val))};")
    return "\n".join(lines)


# --------------------------------------------------------------------------------------
# Identifiers
# --------------------------------------------------------------------------------------
PROJECT = oid("project")
MAIN_GROUP = oid("group.main")
PRODUCTS_GROUP = oid("group.products")
CONFIG_GROUP = oid("group.config")
SYNC_GROUP = oid("syncgroup.HolmApp")
BASE_XCCONFIG = oid("file.Base.xcconfig")
LOCAL_EXAMPLE = oid("file.LocalSigning.xcconfig.example")
PKG_REF = oid("package.local")
PROJECT_CONFIG_LIST = oid("configlist.project")
PROJECT_DEBUG = oid("config.project.debug")
PROJECT_RELEASE = oid("config.project.release")

TARGETS = [
    {
        "key": "ios",
        "name": "Holm",
        "comment": "Holm (iOS)",
        "settings": {
            "SDKROOT": "iphoneos",
            "SUPPORTED_PLATFORMS": "iphoneos iphonesimulator",
            "TARGETED_DEVICE_FAMILY": "1,2",
            "INFOPLIST_FILE": "HolmApp/Resources/Info-iOS.plist",
            "LD_RUNPATH_SEARCH_PATHS": ["$(inherited)", "@executable_path/Frameworks"],
            "ASSETCATALOG_COMPILER_APPICON_NAME": "AppIcon",
        },
        # Paths (relative to the synchronized root group) NOT built into this target.
        "exceptions": [
            "macOS/HolmMacRootView.swift",
            "Resources/AppIcon.icns",
            "Resources/Info-iOS.plist",
            "Resources/Info-macOS.plist",
        ],
    },
    {
        "key": "mac",
        "name": "HolmMac",
        "comment": "HolmMac (macOS)",
        "settings": {
            "SDKROOT": "macosx",
            "SUPPORTED_PLATFORMS": "macosx",
            "INFOPLIST_FILE": "HolmApp/Resources/Info-macOS.plist",
            "LD_RUNPATH_SEARCH_PATHS": ["$(inherited)", "@executable_path/../Frameworks"],
            "COMBINE_HIDPI_IMAGES": "YES",
            "CODE_SIGN_STYLE": "Manual",
            "CODE_SIGN_IDENTITY": "-",
            "DEVELOPMENT_TEAM": "",
            "ENABLE_HARDENED_RUNTIME": "NO",
            "ENABLE_APP_SANDBOX": "NO",
        },
        "exceptions": [
            "iOS/HolmIOSRootView.swift",
            "Resources/Assets.xcassets",
            "Resources/Info-iOS.plist",
            "Resources/Info-macOS.plist",
        ],
    },
]

for t in TARGETS:
    k = t["key"]
    t["id"] = oid(f"target.{k}")
    t["product_ref"] = oid(f"product.{k}")
    t["sources_phase"] = oid(f"phase.sources.{k}")
    t["frameworks_phase"] = oid(f"phase.frameworks.{k}")
    t["resources_phase"] = oid(f"phase.resources.{k}")
    t["config_list"] = oid(f"configlist.{k}")
    t["debug"] = oid(f"config.{k}.debug")
    t["release"] = oid(f"config.{k}.release")
    t["pkg_dep"] = oid(f"pkgdep.HolmKit.{k}")
    t["pkg_build_file"] = oid(f"buildfile.HolmKit.{k}")
    t["exception_set"] = oid(f"exceptionset.{k}")

PROJECT_COMMON = {
    "ALWAYS_SEARCH_USER_PATHS": "NO",
    "CLANG_ENABLE_MODULES": "YES",
    "CLANG_ENABLE_OBJC_ARC": "YES",
    "COPY_PHASE_STRIP": "NO",
    "ENABLE_STRICT_OBJC_MSGSEND": "YES",
    "GCC_NO_COMMON_BLOCKS": "YES",
    "LOCALIZATION_PREFERS_STRING_CATALOGS": "YES",
    "SWIFT_ENABLE_EXPLICIT_MODULES": "NO",
}
PROJECT_DEBUG_SETTINGS = {
    **PROJECT_COMMON,
    "DEBUG_INFORMATION_FORMAT": "dwarf",
    "ENABLE_TESTABILITY": "YES",
    "GCC_DYNAMIC_NO_PIC": "NO",
    "GCC_OPTIMIZATION_LEVEL": "0",
    "GCC_PREPROCESSOR_DEFINITIONS": ["DEBUG=1", "$(inherited)"],
    "MTL_ENABLE_DEBUG_INFO": "INCLUDE_SOURCE",
    "ONLY_ACTIVE_ARCH": "YES",
    "SWIFT_ACTIVE_COMPILATION_CONDITIONS": "DEBUG $(inherited)",
    "SWIFT_OPTIMIZATION_LEVEL": "-Onone",
}
PROJECT_RELEASE_SETTINGS = {
    **PROJECT_COMMON,
    "DEBUG_INFORMATION_FORMAT": "dwarf-with-dsym",
    "ENABLE_NS_ASSERTIONS": "NO",
    "MTL_ENABLE_DEBUG_INFO": "NO",
    "SWIFT_COMPILATION_MODE": "wholemodule",
    "VALIDATE_PRODUCT": "YES",
}


def render() -> str:
    out: list[str] = []
    w = out.append

    w("// !$*UTF8*$!")
    w("{")
    w("\tarchiveVersion = 1;")
    w("\tclasses = {")
    w("\t};")
    w("\tobjectVersion = 77;")
    w("\tobjects = {")
    w("")

    # PBXBuildFile
    w("/* Begin PBXBuildFile section */")
    for t in TARGETS:
        w(
            f"\t\t{t['pkg_build_file']} /* HolmKit in Frameworks */ = "
            f"{{isa = PBXBuildFile; productRef = {t['pkg_dep']} /* HolmKit */; }};"
        )
    w("/* End PBXBuildFile section */")
    w("")

    # PBXFileReference
    w("/* Begin PBXFileReference section */")
    for t in TARGETS:
        w(
            f"\t\t{t['product_ref']} /* Holm.app ({t['key']}) */ = {{isa = PBXFileReference; "
            f"explicitFileType = wrapper.application; includeInIndex = 0; path = Holm.app; "
            f"sourceTree = BUILT_PRODUCTS_DIR; }};"
        )
    w(
        f"\t\t{BASE_XCCONFIG} /* Base.xcconfig */ = {{isa = PBXFileReference; "
        f"lastKnownFileType = text.xcconfig; path = Base.xcconfig; sourceTree = \"<group>\"; }};"
    )
    w(
        f"\t\t{LOCAL_EXAMPLE} /* LocalSigning.xcconfig.example */ = {{isa = PBXFileReference; "
        f"lastKnownFileType = text; path = LocalSigning.xcconfig.example; sourceTree = \"<group>\"; }};"
    )
    w("/* End PBXFileReference section */")
    w("")

    # Exception sets
    w("/* Begin PBXFileSystemSynchronizedBuildFileExceptionSet section */")
    for t in TARGETS:
        w(f"\t\t{t['exception_set']} /* Exceptions for \"HolmApp\" folder in \"{t['name']}\" target */ = {{")
        w("\t\t\tisa = PBXFileSystemSynchronizedBuildFileExceptionSet;")
        w("\t\t\tmembershipExceptions = (")
        for e in t["exceptions"]:
            w(f"\t\t\t\t{q(e)},")
        w("\t\t\t);")
        w(f"\t\t\ttarget = {t['id']} /* {t['name']} */;")
        w("\t\t};")
    w("/* End PBXFileSystemSynchronizedBuildFileExceptionSet section */")
    w("")

    # Synchronized root group
    w("/* Begin PBXFileSystemSynchronizedRootGroup section */")
    w(f"\t\t{SYNC_GROUP} /* HolmApp */ = {{")
    w("\t\t\tisa = PBXFileSystemSynchronizedRootGroup;")
    w("\t\t\texceptions = (")
    for t in TARGETS:
        w(f"\t\t\t\t{t['exception_set']} /* Exceptions for \"HolmApp\" folder in \"{t['name']}\" target */,")
    w("\t\t\t);")
    w("\t\t\tpath = HolmApp;")
    w('\t\t\tsourceTree = "<group>";')
    w("\t\t};")
    w("/* End PBXFileSystemSynchronizedRootGroup section */")
    w("")

    # Frameworks phases
    w("/* Begin PBXFrameworksBuildPhase section */")
    for t in TARGETS:
        w(f"\t\t{t['frameworks_phase']} /* Frameworks */ = {{")
        w("\t\t\tisa = PBXFrameworksBuildPhase;")
        w("\t\t\tbuildActionMask = 2147483647;")
        w("\t\t\tfiles = (")
        w(f"\t\t\t\t{t['pkg_build_file']} /* HolmKit in Frameworks */,")
        w("\t\t\t);")
        w("\t\t\trunOnlyForDeploymentPostprocessing = 0;")
        w("\t\t};")
    w("/* End PBXFrameworksBuildPhase section */")
    w("")

    # Groups
    w("/* Begin PBXGroup section */")
    w(f"\t\t{MAIN_GROUP} = {{")
    w("\t\t\tisa = PBXGroup;")
    w("\t\t\tchildren = (")
    w(f"\t\t\t\t{SYNC_GROUP} /* HolmApp */,")
    w(f"\t\t\t\t{CONFIG_GROUP} /* Config */,")
    w(f"\t\t\t\t{PRODUCTS_GROUP} /* Products */,")
    w("\t\t\t);")
    w('\t\t\tsourceTree = "<group>";')
    w("\t\t};")
    w(f"\t\t{CONFIG_GROUP} /* Config */ = {{")
    w("\t\t\tisa = PBXGroup;")
    w("\t\t\tchildren = (")
    w(f"\t\t\t\t{BASE_XCCONFIG} /* Base.xcconfig */,")
    w(f"\t\t\t\t{LOCAL_EXAMPLE} /* LocalSigning.xcconfig.example */,")
    w("\t\t\t);")
    w("\t\t\tpath = Config;")
    w('\t\t\tsourceTree = "<group>";')
    w("\t\t};")
    w(f"\t\t{PRODUCTS_GROUP} /* Products */ = {{")
    w("\t\t\tisa = PBXGroup;")
    w("\t\t\tchildren = (")
    for t in TARGETS:
        w(f"\t\t\t\t{t['product_ref']} /* Holm.app ({t['key']}) */,")
    w("\t\t\t);")
    w("\t\t\tname = Products;")
    w('\t\t\tsourceTree = "<group>";')
    w("\t\t};")
    w("/* End PBXGroup section */")
    w("")

    # Native targets
    w("/* Begin PBXNativeTarget section */")
    for t in TARGETS:
        w(f"\t\t{t['id']} /* {t['name']} */ = {{")
        w("\t\t\tisa = PBXNativeTarget;")
        w(f"\t\t\tbuildConfigurationList = {t['config_list']} /* Build configuration list for PBXNativeTarget \"{t['name']}\" */;")
        w("\t\t\tbuildPhases = (")
        w(f"\t\t\t\t{t['sources_phase']} /* Sources */,")
        w(f"\t\t\t\t{t['frameworks_phase']} /* Frameworks */,")
        w(f"\t\t\t\t{t['resources_phase']} /* Resources */,")
        w("\t\t\t);")
        w("\t\t\tbuildRules = (")
        w("\t\t\t);")
        w("\t\t\tdependencies = (")
        w("\t\t\t);")
        w("\t\t\tfileSystemSynchronizedGroups = (")
        w(f"\t\t\t\t{SYNC_GROUP} /* HolmApp */,")
        w("\t\t\t);")
        w(f"\t\t\tname = {t['name']};")
        w("\t\t\tpackageProductDependencies = (")
        w(f"\t\t\t\t{t['pkg_dep']} /* HolmKit */,")
        w("\t\t\t);")
        w("\t\t\tproductName = Holm;")
        w(f"\t\t\tproductReference = {t['product_ref']} /* Holm.app ({t['key']}) */;")
        w('\t\t\tproductType = "com.apple.product-type.application";')
        w("\t\t};")
    w("/* End PBXNativeTarget section */")
    w("")

    # Project
    w("/* Begin PBXProject section */")
    w(f"\t\t{PROJECT} /* Project object */ = {{")
    w("\t\t\tisa = PBXProject;")
    w("\t\t\tattributes = {")
    w("\t\t\t\tBuildIndependentTargetsInParallel = 1;")
    w("\t\t\t\tLastSwiftUpdateCheck = 2600;")
    w("\t\t\t\tLastUpgradeCheck = 2600;")
    w("\t\t\t\tTargetAttributes = {")
    for t in TARGETS:
        w(f"\t\t\t\t\t{t['id']} = {{")
        w("\t\t\t\t\t\tCreatedOnToolsVersion = 26.0;")
        w("\t\t\t\t\t};")
    w("\t\t\t\t};")
    w("\t\t\t};")
    w(f"\t\t\tbuildConfigurationList = {PROJECT_CONFIG_LIST} /* Build configuration list for PBXProject \"Holm\" */;")
    w('\t\t\tcompatibilityVersion = "Xcode 14.0";')
    w("\t\t\tdevelopmentRegion = en;")
    w("\t\t\thasScannedForEncodings = 0;")
    w("\t\t\tknownRegions = (")
    w("\t\t\t\ten,")
    w("\t\t\t\tBase,")
    w('\t\t\t\t"zh-Hans",')
    w("\t\t\t);")
    w(f"\t\t\tmainGroup = {MAIN_GROUP};")
    w("\t\t\tminimizedProjectReferenceProxies = 1;")
    w("\t\t\tpackageReferences = (")
    w(f"\t\t\t\t{PKG_REF} /* XCLocalSwiftPackageReference \".\" */,")
    w("\t\t\t);")
    w("\t\t\tpreferredProjectObjectVersion = 77;")
    w(f"\t\t\tproductRefGroup = {PRODUCTS_GROUP} /* Products */;")
    w('\t\t\tprojectDirPath = "";')
    w('\t\t\tprojectRoot = "";')
    w("\t\t\ttargets = (")
    for t in TARGETS:
        w(f"\t\t\t\t{t['id']} /* {t['name']} */,")
    w("\t\t\t);")
    w("\t\t};")
    w("/* End PBXProject section */")
    w("")

    # Resources phases
    w("/* Begin PBXResourcesBuildPhase section */")
    for t in TARGETS:
        w(f"\t\t{t['resources_phase']} /* Resources */ = {{")
        w("\t\t\tisa = PBXResourcesBuildPhase;")
        w("\t\t\tbuildActionMask = 2147483647;")
        w("\t\t\tfiles = (")
        w("\t\t\t);")
        w("\t\t\trunOnlyForDeploymentPostprocessing = 0;")
        w("\t\t};")
    w("/* End PBXResourcesBuildPhase section */")
    w("")

    # Sources phases
    w("/* Begin PBXSourcesBuildPhase section */")
    for t in TARGETS:
        w(f"\t\t{t['sources_phase']} /* Sources */ = {{")
        w("\t\t\tisa = PBXSourcesBuildPhase;")
        w("\t\t\tbuildActionMask = 2147483647;")
        w("\t\t\tfiles = (")
        w("\t\t\t);")
        w("\t\t\trunOnlyForDeploymentPostprocessing = 0;")
        w("\t\t};")
    w("/* End PBXSourcesBuildPhase section */")
    w("")

    # Build configurations
    w("/* Begin XCBuildConfiguration section */")
    w(f"\t\t{PROJECT_DEBUG} /* Debug */ = {{")
    w("\t\t\tisa = XCBuildConfiguration;")
    w(f"\t\t\tbaseConfigurationReference = {BASE_XCCONFIG} /* Base.xcconfig */;")
    w("\t\t\tbuildSettings = {")
    w(settings_block(PROJECT_DEBUG_SETTINGS, 4))
    w("\t\t\t};")
    w("\t\t\tname = Debug;")
    w("\t\t};")
    w(f"\t\t{PROJECT_RELEASE} /* Release */ = {{")
    w("\t\t\tisa = XCBuildConfiguration;")
    w(f"\t\t\tbaseConfigurationReference = {BASE_XCCONFIG} /* Base.xcconfig */;")
    w("\t\t\tbuildSettings = {")
    w(settings_block(PROJECT_RELEASE_SETTINGS, 4))
    w("\t\t\t};")
    w("\t\t\tname = Release;")
    w("\t\t};")
    for t in TARGETS:
        for cfg in ("debug", "release"):
            w(f"\t\t{t[cfg]} /* {cfg.capitalize()} */ = {{")
            w("\t\t\tisa = XCBuildConfiguration;")
            w("\t\t\tbuildSettings = {")
            w(settings_block(t["settings"], 4))
            w("\t\t\t};")
            w(f"\t\t\tname = {cfg.capitalize()};")
            w("\t\t};")
    w("/* End XCBuildConfiguration section */")
    w("")

    # Configuration lists
    w("/* Begin XCConfigurationList section */")
    w(f"\t\t{PROJECT_CONFIG_LIST} /* Build configuration list for PBXProject \"Holm\" */ = {{")
    w("\t\t\tisa = XCConfigurationList;")
    w("\t\t\tbuildConfigurations = (")
    w(f"\t\t\t\t{PROJECT_DEBUG} /* Debug */,")
    w(f"\t\t\t\t{PROJECT_RELEASE} /* Release */,")
    w("\t\t\t);")
    w("\t\t\tdefaultConfigurationIsVisible = 0;")
    w("\t\t\tdefaultConfigurationName = Release;")
    w("\t\t};")
    for t in TARGETS:
        w(f"\t\t{t['config_list']} /* Build configuration list for PBXNativeTarget \"{t['name']}\" */ = {{")
        w("\t\t\tisa = XCConfigurationList;")
        w("\t\t\tbuildConfigurations = (")
        w(f"\t\t\t\t{t['debug']} /* Debug */,")
        w(f"\t\t\t\t{t['release']} /* Release */,")
        w("\t\t\t);")
        w("\t\t\tdefaultConfigurationIsVisible = 0;")
        w("\t\t\tdefaultConfigurationName = Release;")
        w("\t\t};")
    w("/* End XCConfigurationList section */")
    w("")

    # Local package
    w("/* Begin XCLocalSwiftPackageReference section */")
    w(f"\t\t{PKG_REF} /* XCLocalSwiftPackageReference \".\" */ = {{")
    w("\t\t\tisa = XCLocalSwiftPackageReference;")
    w("\t\t\trelativePath = .;")
    w("\t\t};")
    w("/* End XCLocalSwiftPackageReference section */")
    w("")

    w("/* Begin XCSwiftPackageProductDependency section */")
    for t in TARGETS:
        w(f"\t\t{t['pkg_dep']} /* HolmKit */ = {{")
        w("\t\t\tisa = XCSwiftPackageProductDependency;")
        w("\t\t\tproductName = HolmKit;")
        w("\t\t};")
    w("/* End XCSwiftPackageProductDependency section */")

    w("\t};")
    w(f"\trootObject = {PROJECT} /* Project object */;")
    w("}")
    return "\n".join(out) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    parser.add_argument("--check", action="store_true", help="fail if the on-disk project differs")
    args = parser.parse_args()

    text = render()
    if args.check:
        if not args.output.exists() or args.output.read_text() != text:
            print(
                f"ERROR: {args.output} is out of date; run python3 scripts/gen_xcodeproj.py",
                file=sys.stderr,
            )
            return 1
        print(f"OK: {args.output} is up to date")
        return 0

    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(text)
    print(f"==> Wrote {args.output}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
