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
SITE_URL = "https://tony-sha.github.io/holm/"
OG_IMAGE_URL = SITE_URL + "assets/og-card.png"


def software_json_ld(copy, release, canonical_url):
    version = release["tag"].lstrip("v") if release.get("tag") else "0.0.0-source"
    data = {
        "@context": "https://schema.org",
        "@type": "SoftwareApplication",
        "name": "Holm",
        "description": copy["description"],
        "softwareVersion": version,
        "operatingSystem": "macOS 15+, iOS 18+",
        "applicationCategory": "ProductivityApplication",
        "license": "https://opensource.org/licenses/MIT",
        "url": canonical_url,
        "inLanguage": copy["lang"],
        "codeRepository": REPO,
        "image": OG_IMAGE_URL,
        "author": {
            "@type": "Person",
            "name": "tony-sha",
            "url": "https://github.com/tony-sha",
        },
        "offers": {
            "@type": "Offer",
            "price": "0",
            "priceCurrency": "USD",
        },
    }
    if release["status"] == "published" and release.get("dmg_url"):
        data["downloadUrl"] = release["dmg_url"]
    return json.dumps(data, ensure_ascii=False).replace("</", "<\\/")


def write_robots_and_sitemap(output, release):
    (output / "robots.txt").write_text(
        "User-agent: *\n"
        "Allow: /\n"
        f"Sitemap: {SITE_URL}sitemap.xml\n"
    )
    lastmod = release.get("release_date")
    lastmod_line = f"    <lastmod>{html.escape(lastmod)}</lastmod>\n" if lastmod else ""
    alternates = (
        f'    <xhtml:link rel="alternate" hreflang="en" href="{SITE_URL}"/>\n'
        f'    <xhtml:link rel="alternate" hreflang="zh-Hans" href="{SITE_URL}zh/"/>\n'
        f'    <xhtml:link rel="alternate" hreflang="x-default" href="{SITE_URL}"/>\n'
    )
    entries = "".join(
        "  <url>\n"
        f"    <loc>{loc}</loc>\n"
        f"{lastmod_line}"
        f"{alternates}"
        "  </url>\n"
        for loc in (SITE_URL, SITE_URL + "zh/")
    )
    (output / "sitemap.xml").write_text(
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"\n'
        '        xmlns:xhtml="http://www.w3.org/1999/xhtml">\n'
        f"{entries}"
        "</urlset>\n"
    )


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
        canonical_url = SITE_URL + "zh/" if language == "zh" else SITE_URL
        values = {key: html.escape(value, quote=True) for key, value in copy.items()}
        values.update(
            prefix="../" if language == "zh" else "",
            language_target="../" if language == "zh" else "zh/",
            site_url=SITE_URL,
            canonical_url=canonical_url,
            og_image_url=OG_IMAGE_URL,
            json_ld=software_json_ld(copy, release, canonical_url),
        )
        values["download_block"] = download_block(values, release, args.verify_release)
        page = OUTPUT / "zh/index.html" if language == "zh" else OUTPUT / "index.html"
        page.parent.mkdir(parents=True, exist_ok=True)
        page.write_text(template.substitute(values))
    write_robots_and_sitemap(OUTPUT, release)
    (OUTPUT / ".nojekyll").write_text("")
    print("Built build/site/index.html, build/site/zh/index.html, robots.txt and sitemap.xml; release state: " + release["status"])


if __name__ == "__main__":
    main()
