#!/usr/bin/env python3
"""Check static site semantics, SEO metadata, and every local URL at a project-site prefix."""
import json
import pathlib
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
        self.json_ld_blocks = []
        self._in_json_ld = False
        self._json_ld_buf = []
        self.headings = 0
        self.lang = None
        self.feed(file.read_text())

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if "id" in attrs:
            assert attrs["id"] not in self.ids, "Duplicate ID: " + attrs["id"]
            self.ids.add(attrs["id"])
        if tag == "html":
            self.lang = attrs.get("lang")
        if tag == "h1":
            self.headings += 1
        if tag == "img":
            assert "alt" in attrs, "Missing image alternative"
            assert attrs.get("width") and attrs.get("height"), "Image dimensions prevent layout shifts"
        if tag == "meta":
            if "property" in attrs and "content" in attrs:
                self.meta_props[attrs["property"]] = attrs["content"]
            if "name" in attrs and "content" in attrs:
                self.meta_names[attrs["name"]] = attrs["content"]
        if tag == "script" and attrs.get("type") == "application/ld+json":
            self._in_json_ld = True
            self._json_ld_buf = []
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
        if tag == "script" and self._in_json_ld:
            self._in_json_ld = False
            self.json_ld_blocks.append("".join(self._json_ld_buf))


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
    expected_urls = {SITE_URL, SITE_URL + "zh/"}
    expected_alts = {
        "en": SITE_URL,
        "zh-Hans": SITE_URL + "zh/",
        "x-default": SITE_URL,
    }
    assert set(urls) == expected_urls, f"Unexpected sitemap URLs: {sorted(urls)}"
    for loc, alts in urls.items():
        assert alts == expected_alts, f"Unexpected hreflang alternates in sitemap for {loc}: {alts}"


def check_page_seo(page, expected_canonical, release):
    canonicals = [link["href"] for link in page.seo_links if link.get("rel") == "canonical"]
    assert canonicals == [expected_canonical], f"Bad canonical for {page.file}: {canonicals}"

    hreflangs = {
        link["hreflang"]: link["href"]
        for link in page.seo_links
        if link.get("rel") == "alternate" and "hreflang" in link
    }
    expected_hreflangs = {
        "en": SITE_URL,
        "zh-Hans": SITE_URL + "zh/",
        "x-default": SITE_URL,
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


def main():
    copies = json.loads((ROOT / "site/copy.json").read_text())
    release = json.loads((ROOT / "site/release.json").read_text())
    assert set(copies["en"]) == set(copies["zh"]), "Translation keys differ"
    pages = {path.resolve(): Page(path) for path in SITE.rglob("*.html")}
    assert len(pages) == 2
    check_seo_files()
    check_png(ROOT / "site/assets/og-card.png", 1280, 640, 400 * 1024)
    check_png(SITE / "assets/og-card.png", 1280, 640, 400 * 1024)

    link_count = 0
    for path, page in pages.items():
        assert page.lang in ("en", "zh-CN") and page.headings == 1
        expected_canonical = SITE_URL + "zh/" if page.lang == "zh-CN" else SITE_URL
        check_page_seo(page, expected_canonical, release)
        for link in page.links:
            parsed = urllib.parse.urlparse(link)
            assert parsed.scheme in ("", "https"), "Unexpected URL scheme"
            if parsed.scheme:
                assert parsed.netloc == "github.com", "Unexpected remote dependency"
                continue
            assert not link.startswith("/"), "Root-relative URL breaks GitHub project sites"
            target = (path.parent / urllib.parse.unquote(parsed.path)).resolve() if parsed.path else path
            if target.is_dir():
                target /= "index.html"
            assert target.is_relative_to(SITE.resolve()) and target.is_file(), "Missing local target: " + link
            if parsed.fragment and target in pages:
                assert parsed.fragment in pages[target].ids, "Missing anchor: " + link
            link_count += 1
    assert all((SITE / "assets" / name).stat().st_size > 1000 for name in ("local-island.svg", "ghost-preview.svg"))
    print(f"Checked {len(pages)} language pages, {link_count} local URLs, SEO metadata, robots.txt, sitemap.xml, og-card.png (1280x640), semantic landmarks and translation parity.")


if __name__ == "__main__":
    main()
