#!/usr/bin/env python3
"""Check static site semantics, SEO metadata, gallery CSP templates, and every local URL."""
import json
import pathlib
import re
import struct
import urllib.parse
import xml.etree.ElementTree as ET
from html.parser import HTMLParser

ROOT = pathlib.Path(__file__).resolve().parents[1]
SITE = ROOT / "build/site"
SITE_URL = "https://tony-sha.github.io/holm/"
OG_IMAGE_URL = SITE_URL + "assets/og-card.png"
SITEMAP_NS = {
    "sm": "http://www.sitemaps.org/schemas/sitemap/0.9",
    "xhtml": "http://www.w3.org/1999/xhtml",
}


class Page(HTMLParser):
    def __init__(self, file):
        super().__init__()
        self.file = file
        self.ids = set()
        self.links = []
        self.seo_links = []
        self.meta_props = {}
        self.meta_names = {}
        self.meta_http_equiv = {}
        self.json_ld_blocks = []
        self.has_holm_spec = False
        self._in_json_ld = False
        self._json_ld_buf = []
        self.headings = 0
        self.lang = None
        self.sections = {}
        self._section = None
        self.scripts = []
        self.feed(file.read_text())

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == "section":
            self._section = attrs.get("id")
            if self._section in ("sandbox", "install"):
                self.sections[self._section] = []
        if self._section in self.sections:
            self.sections[self._section].append((tag, attrs))
        if tag == "script" and attrs.get("type") != "application/ld+json":
            self.scripts.append(attrs.get("src"))
        if "id" in attrs:
            assert attrs["id"] not in self.ids, f"Duplicate ID in {self.file}: " + attrs["id"]
            self.ids.add(attrs["id"])
        if tag == "html":
            self.lang = attrs.get("lang")
        if tag == "h1":
            self.headings += 1
        if tag == "img":
            assert "alt" in attrs, f"Missing image alternative in {self.file}"
            assert attrs.get("width") and attrs.get("height"), f"Image dimensions prevent layout shifts in {self.file}"
        if tag == "meta":
            if "property" in attrs and "content" in attrs:
                self.meta_props[attrs["property"]] = attrs["content"]
            if "name" in attrs and "content" in attrs:
                self.meta_names[attrs["name"]] = attrs["content"]
            if "http-equiv" in attrs and "content" in attrs:
                self.meta_http_equiv[attrs["http-equiv"].lower()] = attrs["content"]
        if tag == "script" and attrs.get("type") == "application/ld+json":
            self._in_json_ld = True
            self._json_ld_buf = []
        if tag == "script" and attrs.get("type") == "application/json" and attrs.get("id") == "holm-spec":
            self.has_holm_spec = True
        if tag == "link" and attrs.get("rel") in ("canonical", "alternate") and "href" in attrs:
            self.seo_links.append(attrs)
            return
        for key in ("href", "src"):
            if key in attrs:
                self.links.append(attrs[key])

    def handle_data(self, data):
        if self._in_json_ld:
            self._json_ld_buf.append(data)

    def handle_endtag(self, tag):
        if tag == "section":
            self._section = None
        if tag == "script" and self._in_json_ld:
            self._in_json_ld = False
            self.json_ld_blocks.append("".join(self._json_ld_buf))


def check_home_interactions(page):
    prefix = "../" if page.lang == "zh-CN" else ""
    assert page.scripts == [prefix + "assets/site.js"], f"Unexpected homepage scripts in {page.file}"
    assert "#sandbox" in page.links and "sandbox" in page.sections, f"Missing sandbox in {page.file}"
    sandbox = page.sections["sandbox"]
    ids = {attrs.get("id") for _, attrs in sandbox}
    required = {"request-preset", "response-status", "response-json", "sandbox-reset",
                "custom-idea", "pin-surface", "pins", "pin-note", "pin-delete"}
    assert required <= ids, f"Missing sandbox controls in {page.file}: {required - ids}"
    assert any(tag == "a" and attrs.get("href") == "#install" for tag, attrs in sandbox), page.file
    buttons = [attrs for tag, attrs in sandbox if tag == "button"]
    presets = [btn for btn in buttons if "data-preset" in btn]
    expected = ["compare_options", "visual_qa", "blast_radius_gate"]
    assert [btn["data-preset"] for btn in presets] == expected, f"Bad presets in {page.file}"
    for btn in presets:
        assert btn.get("aria-controls") == btn["data-preset"] and btn["data-preset"] in ids, page.file
    assert [btn["data-action"] for btn in buttons if "data-action" in btn] == [
        "revise", "confirm", "request_changes", "approve", "abort", "approve",
    ], f"Unexpected decision actions in {page.file}"

    assert "install" in page.sections, f"Missing #install in {page.file}"
    install = page.sections["install"]
    targets = {attrs.get("id") for tag, attrs in install if tag == "code"}
    copies = [attrs for tag, attrs in install if tag == "button" and "data-copy" in attrs]
    assert targets == {"brew-command", "claude-command", "skill-command", "build-commands"}, page.file
    assert len(copies) == len(targets) and {btn["data-copy"] for btn in copies} == targets, (
        f"Expected a copy button for each install command in {page.file}"
    )
    assert all(btn.get("aria-controls") == btn["data-copy"] for btn in copies), page.file


def check_png(path, expected_w, expected_h, max_bytes):
    assert path.is_file(), f"Missing PNG asset: {path}"
    size = path.stat().st_size
    assert 1024 < size < max_bytes, f"Unexpected PNG size for {path}: {size} bytes"
    data = path.read_bytes()
    assert data[:8] == b"\x89PNG\r\n\x1a\n" and data[12:16] == b"IHDR", f"Invalid PNG header: {path}"
    width, height = struct.unpack(">II", data[16:24])
    assert (width, height) == (expected_w, expected_h), f"Unexpected PNG dimensions for {path}: {width}x{height}"


def check_seo_files():
    robots = SITE / "robots.txt"
    assert robots.is_file(), "Missing robots.txt"
    robots_lines = [line.strip() for line in robots.read_text().splitlines() if line.strip()]
    assert "User-agent: *" in robots_lines, "robots.txt missing User-agent: *"
    assert "Allow: /" in robots_lines, "robots.txt missing Allow: /"
    assert f"Sitemap: {SITE_URL}sitemap.xml" in robots_lines, "robots.txt missing Sitemap URL"

    sitemap = SITE / "sitemap.xml"
    assert sitemap.is_file(), "Missing sitemap.xml"
    tree = ET.fromstring(sitemap.read_text())
    urls = {}
    for url_el in tree.findall("sm:url", SITEMAP_NS):
        loc = url_el.findtext("sm:loc", default="", namespaces=SITEMAP_NS)
        alts = {
            link.attrib["hreflang"]: link.attrib["href"]
            for link in url_el.findall("xhtml:link", SITEMAP_NS)
            if link.attrib.get("rel") == "alternate"
        }
        urls[loc] = alts

    home_alts = {
        "en": SITE_URL,
        "zh-Hans": SITE_URL + "zh/",
        "x-default": SITE_URL,
    }
    gallery_alts = {
        "en": SITE_URL + "gallery/",
        "zh-Hans": SITE_URL + "zh/gallery/",
        "x-default": SITE_URL + "gallery/",
    }
    expected = {
        SITE_URL: home_alts,
        SITE_URL + "zh/": home_alts,
        SITE_URL + "gallery/": gallery_alts,
        SITE_URL + "zh/gallery/": gallery_alts,
    }
    assert set(urls) == set(expected), f"Unexpected sitemap URLs: {sorted(urls)}"
    for loc, expected_alts in expected.items():
        assert urls[loc] == expected_alts, f"Unexpected hreflang alternates in sitemap for {loc}: {urls[loc]}"


def check_page_seo(page, expected_canonical, expected_hreflangs, release):
    canonicals = [link["href"] for link in page.seo_links if link.get("rel") == "canonical"]
    assert canonicals == [expected_canonical], f"Bad canonical for {page.file}: {canonicals}"

    hreflangs = {
        link["hreflang"]: link["href"]
        for link in page.seo_links
        if link.get("rel") == "alternate" and "hreflang" in link
    }
    assert hreflangs == expected_hreflangs, f"Bad hreflang links for {page.file}: {hreflangs}"

    for prop in (
        "og:type", "og:site_name", "og:title", "og:description", "og:url",
        "og:locale", "og:image", "og:image:width", "og:image:height", "og:image:alt",
    ):
        assert page.meta_props.get(prop), f"Missing {prop} in {page.file}"
    assert page.meta_props["og:type"] == "website"
    assert page.meta_props["og:site_name"] == "Holm"
    assert page.meta_props["og:url"] == expected_canonical
    assert page.meta_props["og:image"] == OG_IMAGE_URL
    assert page.meta_props["og:image:width"] == "1280"
    assert page.meta_props["og:image:height"] == "640"

    assert page.meta_names.get("twitter:card") == "summary_large_image"
    for name in ("twitter:title", "twitter:description", "twitter:image"):
        assert page.meta_names.get(name), f"Missing {name} in {page.file}"
    assert page.meta_names["twitter:image"] == OG_IMAGE_URL

    assert len(page.json_ld_blocks) == 1, f"Expected 1 JSON-LD block in {page.file}"
    ld = json.loads(page.json_ld_blocks[0])
    assert ld.get("@context") == "https://schema.org"
    assert ld.get("@type") == "SoftwareApplication"
    assert ld.get("name") == "Holm"
    assert ld.get("operatingSystem") == "macOS 15+, iOS 18+"
    assert ld.get("applicationCategory") == "ProductivityApplication"
    assert ld.get("license") == "https://opensource.org/licenses/MIT"
    assert ld.get("codeRepository") == "https://github.com/tony-sha/holm"
    assert ld.get("url") == expected_canonical
    if release["status"] == "published":
        assert ld.get("softwareVersion") == release["tag"].lstrip("v")
        assert ld.get("downloadUrl") == release["dmg_url"]


def check_template_html(path):
    page = Page(path)
    csp = page.meta_http_equiv.get("content-security-policy", "")
    assert "sha256-" in csp, f"Template missing sha256 CSP in {path}"
    assert "default-src 'none'" in csp, f"Template CSP missing default-src 'none' in {path}"
    assert page.has_holm_spec, f"Template missing <script type='application/json' id='holm-spec'> in {path}"
    for link in page.links:
        parsed = urllib.parse.urlparse(link)
        assert parsed.scheme == "", f"Template contains external/scheme URL '{link}' in {path}"
        assert not link.startswith("/"), f"Template contains root-relative URL '{link}' in {path}"


def main():
    copies = json.loads((ROOT / "site/copy.json").read_text())
    release = json.loads((ROOT / "site/release.json").read_text())
    catalog = json.loads((ROOT / "site/gallery/catalog.json").read_text())
    assert set(copies["en"]) == set(copies["zh"]), "Translation keys differ"
    templates = catalog["templates"]
    starter_templates = [t for t in templates if t.get("tier") == "starter"]
    classic_templates = [t for t in templates if t.get("tier") == "classic"]
    assert len(templates) == 18, f"Expected 18 gallery templates, found {len(templates)}"
    assert len(starter_templates) == 6, f"Expected 6 starter templates, found {len(starter_templates)}"
    assert len(classic_templates) == 12, f"Expected 12 classic templates, found {len(classic_templates)}"
    for gallery_rel in ("gallery/index.html", "zh/gallery/index.html"):
        gallery_html = (SITE / gallery_rel).read_text()
        filter_values = re.findall(r'data-filter="([^"]+)"', gallery_html)
        non_all_filters = [f for f in filter_values if f != "all"]
        assert len(non_all_filters) == 12 and len(set(non_all_filters)) == 12, (
            f"Expected 12 unique theme filter buttons in {gallery_rel}, found {non_all_filters}"
        )

    home_hreflangs = {
        "en": SITE_URL,
        "zh-Hans": SITE_URL + "zh/",
        "x-default": SITE_URL,
    }
    gallery_hreflangs = {
        "en": SITE_URL + "gallery/",
        "zh-Hans": SITE_URL + "zh/gallery/",
        "x-default": SITE_URL + "gallery/",
    }

    seo_specs = [
        (SITE / "index.html", SITE_URL, home_hreflangs, "en"),
        (SITE / "zh/index.html", SITE_URL + "zh/", home_hreflangs, "zh-CN"),
        (SITE / "gallery/index.html", SITE_URL + "gallery/", gallery_hreflangs, "en"),
        (SITE / "zh/gallery/index.html", SITE_URL + "zh/gallery/", gallery_hreflangs, "zh-CN"),
    ]
    seo_pages = {}
    for path, canonical, hreflangs, expected_lang in seo_specs:
        assert path.is_file(), f"Missing SEO page: {path}"
        page = Page(path)
        assert page.lang == expected_lang and page.headings == 1, f"Bad lang/h1 in {path}"
        check_page_seo(page, canonical, hreflangs, release)
        if hreflangs == home_hreflangs:
            check_home_interactions(page)
        seo_pages[path.resolve()] = page

    template_files = sorted((SITE / "gallery/templates").glob("*.html"))
    expected_template_count = len(catalog["templates"]) * 2
    assert len(template_files) == expected_template_count, (
        f"Expected {expected_template_count} template HTML files, found {len(template_files)}"
    )
    for tpl_path in template_files:
        check_template_html(tpl_path)

    all_html = {path.resolve() for path in SITE.rglob("*.html")}
    expected_html = set(seo_pages) | {p.resolve() for p in template_files}
    assert all_html == expected_html, f"Unexpected HTML files in build/site: {sorted(all_html ^ expected_html)}"

    check_seo_files()
    check_png(ROOT / "site/assets/og-card.png", 1280, 640, 400 * 1024)
    check_png(SITE / "assets/og-card.png", 1280, 640, 400 * 1024)

    link_count = 0
    for path, page in seo_pages.items():
        for link in page.links:
            parsed = urllib.parse.urlparse(link)
            assert parsed.scheme in ("", "https"), f"Unexpected URL scheme '{link}' in {path}"
            if parsed.scheme:
                assert parsed.netloc == "github.com", f"Unexpected remote dependency '{link}' in {path}"
                continue
            assert not link.startswith("/"), f"Root-relative URL breaks GitHub project sites: {link}"
            target = (path.parent / urllib.parse.unquote(parsed.path)).resolve() if parsed.path else path
            if target.is_dir():
                target /= "index.html"
            assert target.is_relative_to(SITE.resolve()) and target.is_file(), f"Missing local target: {link} from {path}"
            if parsed.fragment and target in seo_pages:
                assert parsed.fragment in seo_pages[target].ids, f"Missing anchor: {link}"
            link_count += 1

    banned_site_patterns = [
        (re.compile(r"旗舰"), "旗舰"),
        (re.compile(r"\bflagship\b", re.IGNORECASE), "flagship"),
        (re.compile(r"精选推荐"), "精选推荐"),
        (re.compile(r"\bfeatured\s+1\.0\b", re.IGNORECASE), "featured 1.0"),
        (re.compile(r"例行简报"), "例行简报"),
        (re.compile(r"\broutine\s+briefings?\b", re.IGNORECASE), "routine briefing"),
        (re.compile(r"模型与渠道"), "模型与渠道"),
        (re.compile(r"\bmodels\s*&\s*providers\b", re.IGNORECASE), "models & providers"),
        (re.compile(r"\bmagpie\b", re.IGNORECASE), "magpie"),
    ]
    for path in seo_pages:
        content = path.read_text()
        for pat, label in banned_site_patterns:
            assert not pat.search(content), f"Banned marketing/jargon term '{label}' found in {path}"

    assert all(
        (SITE / "assets" / name).stat().st_size > 1000
        for name in (
            "local-island.svg",
            "ghost-preview.svg",
            "hero-15s-a2ui-ghost-timemachine-en.webp",
            "hero-15s-a2ui-ghost-timemachine-zh.webp",
            "loop-01-mcp-bidirectional-panel.webp",
            "loop-01-mcp-bidirectional-panel-zh.webp",
            "loop-dev-primitives.webp",
            "loop-command-primitives.webp",
        )
    )
    dev_webp_size = (SITE / "assets/loop-dev-primitives.webp").stat().st_size
    assert dev_webp_size < 450 * 1024, f"loop-dev-primitives.webp exceeds 450 KiB budget: {dev_webp_size}"
    cmd_webp_size = (SITE / "assets/loop-command-primitives.webp").stat().st_size
    assert cmd_webp_size < 450 * 1024, f"loop-command-primitives.webp exceeds 450 KiB budget: {cmd_webp_size}"
    print(
        f"Checked {len(seo_pages)} SEO pages, {len(template_files)} offline template previews (CSP + #holm-spec), "
        f"{link_count} local URLs, robots.txt, sitemap.xml, og-card.png (1280x640), loop-dev-primitives.webp, loop-command-primitives.webp, "
        "translation parity, sandbox presets, response controls and install copy targets."
    )


if __name__ == "__main__":
    main()
