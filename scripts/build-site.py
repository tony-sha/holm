#!/usr/bin/env python3
"""Build the dependency-free EN/中文 site into build/site, without network access.

--verify-release additionally checks the published GitHub assets (read-only).
"""
import argparse
import html
import json
import pathlib
import re
import shutil
import string
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCE = ROOT / "site"
OUTPUT = ROOT / "build/site"
REPO = "https://github.com/tony-sha/holm"


def download_block(copy, release, verify):
    if release["status"] == "source":
        assert all(release[key] is None for key in ("tag", "dmg_url", "checksums_url")), "Source state must not advertise assets"
        assert not release["developer_id_signed"] and not release["notarized"]
        return '<h3>{}</h3><p>{}</p><a class="text-link" href="{}/blob/main/docs/launch/INSTALL.md">{} →</a>'.format(
            copy["source_title"], copy["source_body"], REPO, copy["source_link"])
    assert release["status"] == "published", "Use source or published release status"
    tag = release["tag"]
    assert re.fullmatch(r"v\d+\.\d+\.\d+(?:-[A-Za-z0-9.-]+)?", tag or ""), "Expected a versioned release tag"
    base = REPO + "/releases/download/" + tag + "/"
    assert release["dmg_url"] == base + "Holm-" + tag[1:] + "-macos-arm64.dmg", "DMG must match the versioned repository asset"
    assert release["checksums_url"] == base + "SHA256SUMS.txt", "Expected the release checksum asset"
    assert not release["notarized"] or release["developer_id_signed"], "Notarization requires Developer ID signing"
    if verify:
        data = json.loads(subprocess.check_output(["gh", "api", "repos/tony-sha/holm/releases/tags/" + tag]))
        assert not data["draft"] and not data["prerelease"], "latest must resolve to a stable, published release"
        urls = {asset["browser_download_url"] for asset in data["assets"] if asset["size"] > 0}
        assert {release["dmg_url"], release["checksums_url"]} <= urls, "Release assets are missing or empty"
    note = copy["signed_note"] if release["notarized"] else (
        copy["signed_unnotarized_note"] if release["developer_id_signed"] else copy["adhoc_note"])
    return '<h3>{}</h3><p>{}</p><a class="text-link" href="{}">{} ↗</a><a class="text-link" href="{}">{}</a><a class="text-link" href="{}/releases/latest">{} →</a>'.format(
        copy["released_title"], note, release["dmg_url"], copy["released_link"], release["checksums_url"], copy["checksum_link"], REPO, copy["release_link"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verify-release", action="store_true")
    args = parser.parse_args()
    copies = json.loads((SOURCE / "copy.json").read_text())
    release = json.loads((SOURCE / "release.json").read_text())
    template = string.Template((SOURCE / "template.html").read_text())
    OUTPUT.mkdir(parents=True, exist_ok=True)
    shutil.copytree(SOURCE / "assets", OUTPUT / "assets", dirs_exist_ok=True)
    shutil.copyfile(ROOT / "docs/assets/holm-icon.svg", OUTPUT / "assets/holm-icon.svg")
    for language, copy in copies.items():
        values = {key: html.escape(value, quote=True) for key, value in copy.items()}
        values.update(prefix="../" if language == "zh" else "", language_target="../" if language == "zh" else "zh/")
        values["download_block"] = download_block(values, release, args.verify_release)
        page = OUTPUT / "zh/index.html" if language == "zh" else OUTPUT / "index.html"
        page.parent.mkdir(parents=True, exist_ok=True)
        page.write_text(template.substitute(values))
    (OUTPUT / ".nojekyll").write_text("")
    print("Built build/site/index.html and build/site/zh/index.html; release state: " + release["status"])


if __name__ == "__main__":
    main()
