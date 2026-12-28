#!/usr/bin/env python3
"""Generate apple/Holm.xcodeproj/project.pbxproj (pure standard library, no xcodegen).

The project uses Xcode 16+ `PBXFileSystemSynchronizedRootGroup` (objectVersion 77), so adding or
removing source files under apple/HolmApp/ or apple/HolmWidgetExtension/ never requires touching
the project file again.

Layout produced
  * target `Holm`                - iOS 18+ app   (iphoneos / iphonesimulator), embeds HolmWidgetExtension.appex
  * target `HolmMac`             - macOS 15+ app (macosx), PRODUCT_NAME is also "Holm"
  * target `HolmWidgetExtension` - iOS 18+ WidgetKit extension (dev.holm.app.widget), depends ONLY on
                                   zero-Rust pure-Swift `HolmWidgetShared`
  * build settings come from apple/Config/Base.xcconfig, which `#include?`s the gitignored
    apple/Config/LocalSigning.xcconfig. Conditional App Group entitlements stay empty (`""`) by
    default so Personal Team / Simulator / `CODE_SIGNING_ALLOWED=NO` builds succeed out of the box.
  * PrivacyInfo.xcprivacy under apple/HolmApp/iOS/ is automatically picked up by the
    synchronized root group for both Holm and HolmMac when present.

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
WIDGET_SYNC_GROUP = oid("syncgroup.HolmWidgetExtension")
UITEST_SYNC_GROUP = oid("syncgroup.HolmAppUITests")
BASE_XCCONFIG = oid("file.Base.xcconfig")
LOCAL_EXAMPLE = oid("file.LocalSigning.xcconfig.example")
PKG_REF = oid("package.local")
PROJECT_CONFIG_LIST = oid("configlist.project")
PROJECT_DEBUG = oid("config.project.debug")
PROJECT_RELEASE = oid("config.project.release")

# Embedding HolmWidgetExtension into iOS Holm target
WIDGET_PROXY = oid("proxy.ios.widget")
WIDGET_TARGET_DEP = oid("targetdep.ios.widget")
WIDGET_EMBED_BUILD_FILE = oid("buildfile.embed.widget")
IOS_EMBED_PHASE = oid("phase.embed.extensions.ios")

# UI test bundle targeting the iOS Holm app
UITEST_PROXY = oid("proxy.uitests.app")
UITEST_TARGET_DEP = oid("targetdep.uitests.app")

TARGETS = [
    {
        "key": "ios",
        "name": "Holm",
        "comment": "Holm (iOS)",
        "product_name": "Holm",
        "product_path": "Holm.app",
        "explicit_file_type": "wrapper.application",
        "product_type": "com.apple.product-type.application",
        "sync_group": SYNC_GROUP,
        "sync_group_name": "HolmApp",
        "pkg_product": "HolmKit",
        "embed_widget": True,
        "settings": {
            "SDKROOT": "iphoneos",
            "SUPPORTED_PLATFORMS": "iphoneos iphonesimulator",
            "TARGETED_DEVICE_FAMILY": "1,2",
            "INFOPLIST_FILE": "HolmApp/Resources/Info-iOS.plist",
            "LD_RUNPATH_SEARCH_PATHS": ["$(inherited)", "@executable_path/Frameworks"],
            "ASSETCATALOG_COMPILER_APPICON_NAME": "AppIcon",
            "CODE_SIGN_ENTITLEMENTS": "$(HOLM_APP_ENTITLEMENTS)",
        },
        # Paths (relative to the synchronized root group) NOT built into this target.
        "exceptions": [
            "macOS/HolmMacRootView.swift",
            "macOS/HolmMenuBarExtraView.swift",
            "macOS/AgentMcpSettingsView.swift",
            "macOS/McpDecisionPanelController.swift",
            "macOS/McpQuickstartWelcomeCard.swift",
            "macOS/RecentDecisionsView.swift",
            "Resources/AppIcon.icns",
            "Resources/Info-iOS.plist",
            "Resources/Info-macOS.plist",
        ],
    },
    {
        "key": "mac",
        "name": "HolmMac",
        "comment": "HolmMac (macOS)",
        "product_name": "Holm",
        "product_path": "Holm.app",
        "explicit_file_type": "wrapper.application",
        "product_type": "com.apple.product-type.application",
        "sync_group": SYNC_GROUP,
        "sync_group_name": "HolmApp",
        "pkg_product": "HolmKit",
        "embed_widget": False,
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
    {
        "key": "widget",
        "name": "HolmWidgetExtension",
        "comment": "HolmWidgetExtension (iOS)",
        "product_name": "HolmWidgetExtension",
        "product_path": "HolmWidgetExtension.appex",
        "explicit_file_type": "wrapper.app-extension",
        "product_type": "com.apple.product-type.app-extension",
        "sync_group": WIDGET_SYNC_GROUP,
        "sync_group_name": "HolmWidgetExtension",
        "pkg_product": "HolmWidgetShared",
        "embed_widget": False,
        "settings": {
            "SDKROOT": "iphoneos",
            "SUPPORTED_PLATFORMS": "iphoneos iphonesimulator",
            "TARGETED_DEVICE_FAMILY": "1,2",
            "PRODUCT_NAME": "HolmWidgetExtension",
            "PRODUCT_BUNDLE_IDENTIFIER": "$(HOLM_BUNDLE_ID_PREFIX).app.widget",
            "INFOPLIST_FILE": "HolmWidgetExtension/Info.plist",
            "SKIP_INSTALL": "YES",
            "APPLICATION_EXTENSION_API_ONLY": "YES",
            "CODE_SIGN_ENTITLEMENTS": "$(HOLM_WIDGET_ENTITLEMENTS)",
            "LD_RUNPATH_SEARCH_PATHS": [
                "$(inherited)",
                "@executable_path/Frameworks",
                "@executable_path/../../Frameworks",
            ],
            "ASSETCATALOG_COMPILER_APPICON_NAME": "",
            "SWIFT_EMIT_LOC_STRINGS": "YES",
        },
        "exceptions": [
            "Info.plist",
        ],
    },
    {
        "key": "uitests",
        "name": "HolmUITests",
        "comment": "HolmUITests (iOS UI tests)",
        "product_name": "HolmUITests",
        "product_path": "HolmUITests.xctest",
        "explicit_file_type": "wrapper.cfbundle",
        "product_type": "com.apple.product-type.bundle.ui-testing",
        "sync_group": UITEST_SYNC_GROUP,
        "sync_group_name": "HolmAppUITests",
        "pkg_product": None,
        "embed_widget": False,
        "app_dependency": True,
        "settings": {
            "SDKROOT": "iphoneos",
            "SUPPORTED_PLATFORMS": "iphoneos iphonesimulator",
            "TARGETED_DEVICE_FAMILY": "1,2",
            "GENERATE_INFOPLIST_FILE": "YES",
            "PRODUCT_NAME": "HolmUITests",
            "PRODUCT_MODULE_NAME": "HolmUITests",
            "PRODUCT_BUNDLE_IDENTIFIER": "$(HOLM_BUNDLE_ID_PREFIX).app.uitests",
            "TEST_TARGET_NAME": "Holm",
            "LD_RUNPATH_SEARCH_PATHS": ["$(inherited)", "@executable_path/Frameworks", "@loader_path/Frameworks"],
        },
        "exceptions": [],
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
    t["pkg_dep"] = oid(f"pkgdep.{t['pkg_product']}.{k}") if t.get("pkg_product") else None
    t["pkg_build_file"] = oid(f"buildfile.{t['pkg_product']}.{k}") if t.get("pkg_product") else None
    t["exception_set"] = oid(f"exceptionset.{k}")

TARGET_BY_KEY = {t["key"]: t for t in TARGETS}

PROJECT_COMMON = {
    "ALWAYS_SEARCH_USER_PATHS": "NO",
    "CLANG_ENABLE_MODULES": "YES",
    "CLANG_ENABLE_OBJC_ARC": "YES",
    "COPY_PHASE_STRIP": "NO",
    "ENABLE_STRICT_OBJC_MSGSEND": "YES",
    "GCC_NO_COMMON_BLOCKS": "YES",
    "HOLM_APP_ENTITLEMENTS": "",
    "HOLM_APP_GROUP_ID": "",
    "HOLM_WIDGET_ENTITLEMENTS": "",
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

    widget_target = TARGET_BY_KEY["widget"]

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
        if not t.get("pkg_product"):
            continue
        w(
            f"\t\t{t['pkg_build_file']} /* {t['pkg_product']} in Frameworks */ = "
            f"{{isa = PBXBuildFile; productRef = {t['pkg_dep']} /* {t['pkg_product']} */; }};"
        )
    w(
        f"\t\t{WIDGET_EMBED_BUILD_FILE} /* {widget_target['product_path']} in Embed Foundation Extensions */ = "
        f"{{isa = PBXBuildFile; fileRef = {widget_target['product_ref']} /* {widget_target['product_path']} */; "
        f"settings = {{ATTRIBUTES = (RemoveHeadersOnCopy, ); }}; }};"
    )
    w("/* End PBXBuildFile section */")
    w("")

    # PBXContainerItemProxy
    w("/* Begin PBXContainerItemProxy section */")
    w(f"\t\t{WIDGET_PROXY} /* PBXContainerItemProxy */ = {{")
    w("\t\t\tisa = PBXContainerItemProxy;")
    w(f"\t\t\tcontainerPortal = {PROJECT} /* Project object */;")
    w("\t\t\tproxyType = 1;")
    w(f"\t\t\tremoteGlobalIDString = {widget_target['id']};")
    w(f"\t\t\tremoteInfo = {widget_target['name']};")
    w("\t\t};")
    ios_target = TARGET_BY_KEY["ios"]
    w(f"\t\t{UITEST_PROXY} /* PBXContainerItemProxy */ = {{")
    w("\t\t\tisa = PBXContainerItemProxy;")
    w(f"\t\t\tcontainerPortal = {PROJECT} /* Project object */;")
    w("\t\t\tproxyType = 1;")
    w(f"\t\t\tremoteGlobalIDString = {ios_target['id']};")
    w(f"\t\t\tremoteInfo = {ios_target['name']};")
    w("\t\t};")
    w("/* End PBXContainerItemProxy section */")
    w("")

    # PBXCopyFilesBuildPhase
    w("/* Begin PBXCopyFilesBuildPhase section */")
    w(f"\t\t{IOS_EMBED_PHASE} /* Embed Foundation Extensions */ = {{")
    w("\t\t\tisa = PBXCopyFilesBuildPhase;")
    w("\t\t\tbuildActionMask = 2147483647;")
    w('\t\t\tdstPath = "";')
    w("\t\t\tdstSubfolderSpec = 13;")
    w("\t\t\tfiles = (")
    w(
        f"\t\t\t\t{WIDGET_EMBED_BUILD_FILE} /* {widget_target['product_path']} in Embed Foundation Extensions */,"
    )
    w("\t\t\t);")
    w('\t\t\tname = "Embed Foundation Extensions";')
    w("\t\t\trunOnlyForDeploymentPostprocessing = 0;")
    w("\t\t};")
    w("/* End PBXCopyFilesBuildPhase section */")
    w("")

    # PBXFileReference
    w("/* Begin PBXFileReference section */")
    for t in TARGETS:
        w(
            f"\t\t{t['product_ref']} /* {t['product_path']} ({t['key']}) */ = {{isa = PBXFileReference; "
            f"explicitFileType = {q(t['explicit_file_type'])}; includeInIndex = 0; "
            f"path = {q(t['product_path'])}; sourceTree = BUILT_PRODUCTS_DIR; }};"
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
        if not t["exceptions"]:
            continue
        w(
            f"\t\t{t['exception_set']} /* Exceptions for \"{t['sync_group_name']}\" folder in \"{t['name']}\" target */ = {{"
        )
        w("\t\t\tisa = PBXFileSystemSynchronizedBuildFileExceptionSet;")
        w("\t\t\tmembershipExceptions = (")
        for e in t["exceptions"]:
            w(f"\t\t\t\t{q(e)},")
        w("\t\t\t);")
        w(f"\t\t\ttarget = {t['id']} /* {t['name']} */;")
        w("\t\t};")
    w("/* End PBXFileSystemSynchronizedBuildFileExceptionSet section */")
    w("")

    # Synchronized root groups
    w("/* Begin PBXFileSystemSynchronizedRootGroup section */")
    w(f"\t\t{SYNC_GROUP} /* HolmApp */ = {{")
    w("\t\t\tisa = PBXFileSystemSynchronizedRootGroup;")
    w("\t\t\texceptions = (")
    for t in TARGETS:
        if t["sync_group"] == SYNC_GROUP and t["exceptions"]:
            w(
                f"\t\t\t\t{t['exception_set']} /* Exceptions for \"HolmApp\" folder in \"{t['name']}\" target */,"
            )
    w("\t\t\t);")
    w("\t\t\tpath = HolmApp;")
    w('\t\t\tsourceTree = "<group>";')
    w("\t\t};")
    w(f"\t\t{WIDGET_SYNC_GROUP} /* HolmWidgetExtension */ = {{")
    w("\t\t\tisa = PBXFileSystemSynchronizedRootGroup;")
    w("\t\t\texceptions = (")
    if widget_target["exceptions"]:
        w(
            f"\t\t\t\t{widget_target['exception_set']} /* Exceptions for \"HolmWidgetExtension\" folder in \"HolmWidgetExtension\" target */,"
        )
    w("\t\t\t);")
    w("\t\t\tpath = HolmWidgetExtension;")
    w('\t\t\tsourceTree = "<group>";')
    w("\t\t};")
    w(f"\t\t{UITEST_SYNC_GROUP} /* HolmAppUITests */ = {{")
    w("\t\t\tisa = PBXFileSystemSynchronizedRootGroup;")
    w("\t\t\tpath = HolmAppUITests;")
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
        if t.get("pkg_product"):
            w(f"\t\t\t\t{t['pkg_build_file']} /* {t['pkg_product']} in Frameworks */,")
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
    w(f"\t\t\t\t{WIDGET_SYNC_GROUP} /* HolmWidgetExtension */,")
    w(f"\t\t\t\t{UITEST_SYNC_GROUP} /* HolmAppUITests */,")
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
        w(f"\t\t\t\t{t['product_ref']} /* {t['product_path']} ({t['key']}) */,")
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
        w(
            f"\t\t\tbuildConfigurationList = {t['config_list']} /* Build configuration list for PBXNativeTarget \"{t['name']}\" */;"
        )
        w("\t\t\tbuildPhases = (")
        w(f"\t\t\t\t{t['sources_phase']} /* Sources */,")
        w(f"\t\t\t\t{t['frameworks_phase']} /* Frameworks */,")
        w(f"\t\t\t\t{t['resources_phase']} /* Resources */,")
        if t["embed_widget"]:
            w(f"\t\t\t\t{IOS_EMBED_PHASE} /* Embed Foundation Extensions */,")
        w("\t\t\t);")
        w("\t\t\tbuildRules = (")
        w("\t\t\t);")
        w("\t\t\tdependencies = (")
        if t["embed_widget"]:
            w(f"\t\t\t\t{WIDGET_TARGET_DEP} /* PBXTargetDependency */,")
        if t.get("app_dependency"):
            w(f"\t\t\t\t{UITEST_TARGET_DEP} /* PBXTargetDependency */,")
        w("\t\t\t);")
        w("\t\t\tfileSystemSynchronizedGroups = (")
        w(f"\t\t\t\t{t['sync_group']} /* {t['sync_group_name']} */,")
        w("\t\t\t);")
        w(f"\t\t\tname = {t['name']};")
        w("\t\t\tpackageProductDependencies = (")
        if t.get("pkg_product"):
            w(f"\t\t\t\t{t['pkg_dep']} /* {t['pkg_product']} */,")
        w("\t\t\t);")
        w(f"\t\t\tproductName = {q(t['product_name'])};")
        w(f"\t\t\tproductReference = {t['product_ref']} /* {t['product_path']} ({t['key']}) */;")
        w(f"\t\t\tproductType = {q(t['product_type'])};")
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
        if t.get("app_dependency"):
            w(f"\t\t\t\t\t\tTestTargetID = {ios_target['id']};")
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

    # Target dependencies
    w("/* Begin PBXTargetDependency section */")
    w(f"\t\t{WIDGET_TARGET_DEP} /* PBXTargetDependency */ = {{")
    w("\t\t\tisa = PBXTargetDependency;")
    w(f"\t\t\ttarget = {widget_target['id']} /* {widget_target['name']} */;")
    w(f"\t\t\ttargetProxy = {WIDGET_PROXY} /* PBXContainerItemProxy */;")
    w("\t\t};")
    w(f"\t\t{UITEST_TARGET_DEP} /* PBXTargetDependency */ = {{")
    w("\t\t\tisa = PBXTargetDependency;")
    w(f"\t\t\ttarget = {ios_target['id']} /* {ios_target['name']} */;")
    w(f"\t\t\ttargetProxy = {UITEST_PROXY} /* PBXContainerItemProxy */;")
    w("\t\t};")
    w("/* End PBXTargetDependency section */")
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
        w(
            f"\t\t{t['config_list']} /* Build configuration list for PBXNativeTarget \"{t['name']}\" */ = {{"
        )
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
        if not t.get("pkg_product"):
            continue
        w(f"\t\t{t['pkg_dep']} /* {t['pkg_product']} */ = {{")
        w("\t\t\tisa = XCSwiftPackageProductDependency;")
        w(f"\t\t\tproductName = {q(t['pkg_product'])};")
        w("\t\t};")
    w("/* End XCSwiftPackageProductDependency section */")

    w("\t};")
    w(f"\trootObject = {PROJECT} /* Project object */;")
    w("}")
    return "\n".join(out) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(
        description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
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
