#!/usr/bin/env python3
"""Build the dependency-free EN/中文 site and zero-backend template gallery into build/site.

Pure Python, zero Rust, zero network access.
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
GALLERY_SOURCE = SOURCE / "gallery"
OUTPUT = ROOT / "build/site"
REPO = "https://github.com/tony-sha/holm"
SITE_URL = "https://tony-sha.github.io/holm/"
OG_IMAGE_URL = SITE_URL + "assets/og-card.png"

GALLERY_COPY = {
    "en": {
        "lang": "en",
        "other_lang": "zh-CN",
        "language_label": "简体中文",
        "title": "Holm Template Gallery — Zero-Backend Island Previews",
        "description": "Explore {count} curated Holm island templates across {style_count} signature themes. Read-only offline HTML previews with zero network requests and 1-second blueprint cloning.",
        "og_locale": "en_US",
        "og_locale_alternate": "zh_CN",
        "og_image_alt": "Holm Template Gallery — {count} curated local-first island templates with distinct themes.",
        "skip": "Skip to content",
        "home": "Holm home",
        "navigation": "Main navigation",
        "nav_home": "Home",
        "nav_gallery": "Gallery",
        "eyebrow": "CURATED BLUEPRINTS · ZERO BACKEND",
        "heading": "Start with a crafted island.",
        "intro": "{count} curated local-first templates, each paired with a signature Holm theme style and declarative local reminder rule.",
        "honesty_note": "Read-only previews with filtering & theme toggle — import into Holm App for interactive CRUD.",
        "filter_label": "Filter templates by theme",
        "filter_all": "All themes",
        "grid_label": "Template catalog",
        "starter_heading": "Built-in Islands",
        "starter_intro": "Thoughtfully crafted everyday spaces with IR v1.0 archetypes, offline HTML cards, and zero API key needed to explore.",
        "classic_heading": "12 Classic Theme Templates",
        "classic_intro": "Original signature templates spanning all 12 Holm theme styles and declarative local reminders.",
        "tier_starter_badge": "Built-in 1.0",
        "copy_link": "Copy holm:// link",
        "copied_link": "Copied",
        "prompt_copy": "Copy this short QR deep link:",
        "blueprint_eyebrow": "HONEST 3-TIER BLUEPRINTS",
        "blueprint_title": "Share structures. Never your data.",
        "blueprint_body": "Official templates share via ~60 B short QR deep links. Compact custom islands (≤1,400 B) embed self-contained offline QR codes. Larger islands honestly downgrade to .holm.html / .holm.json files or clipboard blueprints — zero unscannable codes and zero real records.",
        "install_cta": "Get Holm for macOS",
        "footer_note": "Native tools. Local data. Room to grow.",
        "footer_navigation": "Footer navigation",
        "footer_privacy": "Privacy",
    },
    "zh": {
        "lang": "zh-CN",
        "other_lang": "en",
        "language_label": "English",
        "title": "Holm 模板画廊 — 零后端小岛蓝图预览",
        "description": "精选 {count} 座 Holm 互动模板与 {style_count} 套标志性主题皮肤。零后端单文件离线 HTML 只读预览，支持 1 秒深链克隆。",
        "og_locale": "zh_CN",
        "og_locale_alternate": "en_US",
        "og_image_alt": "Holm 模板画廊 — {count} 座精选本地优先小岛模板与标志性主题。",
        "skip": "跳到正文",
        "home": "Holm 首页",
        "navigation": "主导航",
        "nav_home": "首页",
        "nav_gallery": "模板画廊",
        "eyebrow": "精选蓝图 · 零后端纯静态",
        "heading": "从一座打磨好的小\u2060岛开始。",
        "intro": "{count} 座官方精选本地优先模板，每座配 1 套标志性主题皮肤与纯本地定时提醒。",
        "honesty_note": "可筛选与切换主题的只读预览 — 导入 Holm App 后可交互增删改查。",
        "filter_label": "按主题筛选模板",
        "filter_all": "全部主题",
        "grid_label": "模板列表",
        "starter_heading": "内置小岛",
        "starter_intro": "为真实生活场景打磨的内置小岛，支持离线单文件卡片，无需密钥即可体验。",
        "classic_heading": "12 套经典主题模板",
        "classic_intro": "覆盖全部 12 套 Holm 主题皮肤与纯本地定时提醒的经典模板。",
        "tier_starter_badge": "内置小岛",
        "copy_link": "复制 holm:// 短链",
        "copied_link": "已复制",
        "prompt_copy": "复制短链二维码链接：",
        "blueprint_eyebrow": "诚实三层自适应蓝图协议",
        "blueprint_title": "只分享结构，零真实数据。",
        "blueprint_body": "官方模板使用约 60 B 的短链二维码秒扫克隆；精简自建岛（≤1,400 B）生成离线自包含二维码；复杂自建岛诚实降级为 .holm.html / .holm.json 或剪贴板文本，绝不生成扫不出的超高密度死码。",
        "install_cta": "在 Mac 上获取 Holm",
        "footer_note": "原生工具，本地数据，慢慢生长。",
        "footer_navigation": "页尾导航",
        "footer_privacy": "隐私说明",
    },
}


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

    def url_entry(loc, en_href, zh_href):
        return (
            "  <url>\n"
            f"    <loc>{loc}</loc>\n"
            f"{lastmod_line}"
            f'    <xhtml:link rel="alternate" hreflang="en" href="{en_href}"/>\n'
            f'    <xhtml:link rel="alternate" hreflang="zh-Hans" href="{zh_href}"/>\n'
            f'    <xhtml:link rel="alternate" hreflang="x-default" href="{en_href}"/>\n'
            "  </url>\n"
        )

    entries = "".join([
        url_entry(SITE_URL, SITE_URL, SITE_URL + "zh/"),
        url_entry(SITE_URL + "zh/", SITE_URL, SITE_URL + "zh/"),
        url_entry(SITE_URL + "gallery/", SITE_URL + "gallery/", SITE_URL + "zh/gallery/"),
        url_entry(SITE_URL + "zh/gallery/", SITE_URL + "gallery/", SITE_URL + "zh/gallery/"),
    ])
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


def build_gallery(release):
    catalog = json.loads((GALLERY_SOURCE / "catalog.json").read_text())
    gallery_template = string.Template((GALLERY_SOURCE / "template.html").read_text())
    templates_out = OUTPUT / "gallery/templates"
    templates_out.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(GALLERY_SOURCE / "gallery.css", OUTPUT / "gallery/gallery.css")
    shutil.copyfile(GALLERY_SOURCE / "gallery.js", OUTPUT / "gallery/gallery.js")
    for tpl_file in sorted((GALLERY_SOURCE / "templates").glob("*.html")):
        shutil.copyfile(tpl_file, templates_out / tpl_file.name)

    template_count = len(catalog["templates"])
    style_count = len({item["style"] for item in catalog["templates"]})

    for language in ("en", "zh"):
        raw_copy = GALLERY_COPY[language]
        copy = {
            k: v.format(count=template_count, style_count=style_count)
            for k, v in raw_copy.items()
        }
        canonical_url = SITE_URL + ("zh/gallery/" if language == "zh" else "gallery/")
        asset_prefix = "../../" if language == "zh" else "../"
        tpl_prefix = "../../gallery/templates/" if language == "zh" else "templates/"
        home_href = "../"
        language_target = "../../gallery/" if language == "zh" else "../zh/gallery/"

        seen_styles = set()
        filter_button_parts = []
        for item in catalog["templates"]:
            style = item["style"]
            if style in seen_styles:
                continue
            seen_styles.add(style)
            filter_button_parts.append(
                f'<button type="button" data-filter="{html.escape(style, quote=True)}" aria-pressed="false">'
                f'{html.escape(item[language]["style_label"])}</button>'
            )
        filter_buttons = "\n        ".join(filter_button_parts)

        def render_card(item, is_starter=False):
            loc = item[language]
            slug = item["slug"]
            style = item["style"]
            accent = item["accent"]
            preview_href = f"{tpl_prefix}{slug}.{language}.html"
            deep_link = f"holm://gallery/{slug}?theme={style}&accent={accent}"
            tier_cls = " tpl-card-starter" if is_starter else ""
            tier_badge = (
                f'<span class="tpl-tier-pill">{html.escape(copy["tier_starter_badge"])}</span>'
                if is_starter
                else ""
            )
            return (
                f'<article class="tpl-card{tier_cls}" data-style="{html.escape(style, quote=True)}" data-tier="{html.escape(item.get("tier", "classic"), quote=True)}">\n'
                f'        <div class="tpl-swatch swatch-{html.escape(style, quote=True)}">\n'
                f'          <div class="tpl-badge-row">\n'
                f'            <span class="tpl-style-pill">{html.escape(loc["style_label"])}</span>\n'
                f'            {tier_badge}<span class="tpl-meta-pill">{html.escape(loc["highlight"])}</span>\n'
                f'          </div>\n'
                f'          <div class="tpl-swatch-title">{html.escape(loc["name"])}</div>\n'
                f'        </div>\n'
                f'        <div class="tpl-body">\n'
                f'          <p>{html.escape(loc["tagline"])}</p>\n'
                f'          <div class="tpl-actions">\n'
                f'            <a class="tpl-btn primary" href="{html.escape(preview_href, quote=True)}">{html.escape(loc["preview_label"])}</a>\n'
                f'            <button type="button" class="tpl-btn ghost" data-copy-uri="{html.escape(deep_link, quote=True)}" '
                f'data-copied-label="{html.escape(copy["copied_link"], quote=True)}" '
                f'data-prompt-label="{html.escape(copy["prompt_copy"], quote=True)}">{html.escape(copy["copy_link"])}</button>\n'
                f'          </div>\n'
                f'          <div class="tpl-uri">{html.escape(deep_link)}</div>\n'
                f'        </div>\n'
                f'      </article>'
            )

        starter_items = [item for item in catalog["templates"] if item.get("tier") == "starter"]
        classic_items = [item for item in catalog["templates"] if item.get("tier") != "starter"]
        starter_cards = "\n      ".join(render_card(item, is_starter=True) for item in starter_items)
        classic_cards = "\n      ".join(render_card(item, is_starter=False) for item in classic_items)

        values = {key: html.escape(val, quote=True) for key, val in copy.items()}
        values.update(
            site_url=SITE_URL,
            canonical_url=canonical_url,
            og_image_url=OG_IMAGE_URL,
            asset_prefix=asset_prefix,
            home_href=home_href,
            language_target=language_target,
            json_ld=software_json_ld(copy, release, canonical_url),
            filter_buttons=filter_buttons,
            starter_cards=starter_cards,
            classic_cards=classic_cards,
        )
        out_path = OUTPUT / ("zh/gallery/index.html" if language == "zh" else "gallery/index.html")
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(gallery_template.substitute(values))
    return template_count


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verify-release", action="store_true")
    args = parser.parse_args()
    copies = json.loads((SOURCE / "copy.json").read_text())
    release = json.loads((SOURCE / "release.json").read_text())
    catalog = json.loads((GALLERY_SOURCE / "catalog.json").read_text())
    starter_items = [item for item in catalog["templates"] if item.get("tier") == "starter"]
    template = string.Template((SOURCE / "template.html").read_text())
    OUTPUT.mkdir(parents=True, exist_ok=True)
    shutil.copytree(SOURCE / "assets", OUTPUT / "assets", dirs_exist_ok=True)
    shutil.copyfile(ROOT / "docs/assets/holm-icon.svg", OUTPUT / "assets/holm-icon.svg")
    shutil.copyfile(SOURCE / "release.json", OUTPUT / "release.json")
    for language, copy in copies.items():
        canonical_url = SITE_URL + "zh/" if language == "zh" else SITE_URL
        prefix = "../" if language == "zh" else ""
        home_starter_cards = "\n        ".join(
            f'<a class="starter-card" href="{prefix}gallery/templates/{html.escape(item["slug"], quote=True)}.{language}.html">'
            f'<span class="starter-style">{html.escape(item[language]["style_label"])}</span>'
            f'<h3>{html.escape(item[language]["name"])}</h3>'
            f'<p>{html.escape(item[language]["tagline"])}</p>'
            f'<span class="starter-meta">{html.escape(item[language]["highlight"])} →</span>'
            f'</a>'
            for item in starter_items
        )
        values = {key: html.escape(value, quote=True) for key, value in copy.items()}
        hero_media = (
            "loop-01-mcp-bidirectional-panel-zh.webp"
            if language == "zh"
            else "loop-01-mcp-bidirectional-panel.webp"
        )
        second_media = (
            "hero-15s-a2ui-ghost-timemachine-zh.webp"
            if language == "zh"
            else "hero-15s-a2ui-ghost-timemachine-en.webp"
        )
        command_primitives_media = "loop-command-primitives.webp"
        dev_primitives_media = "loop-dev-primitives.webp"
        values.update(
            prefix=prefix,
            hero_media=hero_media,
            second_media=second_media,
            command_primitives_media=command_primitives_media,
            dev_primitives_media=dev_primitives_media,
            language_target="../" if language == "zh" else "zh/",
            site_url=SITE_URL,
            canonical_url=canonical_url,
            og_image_url=OG_IMAGE_URL,
            json_ld=software_json_ld(copy, release, canonical_url),
            starter_cards=home_starter_cards,
        )
        values["download_block"] = download_block(values, release, args.verify_release)
        page = OUTPUT / "zh/index.html" if language == "zh" else OUTPUT / "index.html"
        page.parent.mkdir(parents=True, exist_ok=True)
        page.write_text(template.substitute(values))
    template_count = build_gallery(release)
    write_robots_and_sitemap(OUTPUT, release)
    (OUTPUT / ".nojekyll").write_text("")
    print(f"Built build/site (home EN/ZH, gallery EN/ZH, {template_count * 2} template previews), robots.txt and sitemap.xml; release state: " + release["status"])


if __name__ == "__main__":
    main()
