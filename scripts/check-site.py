#!/usr/bin/env python3
"""Check static site semantics and every local URL at a project-site prefix."""
import json
import pathlib
import urllib.parse
from html.parser import HTMLParser

ROOT = pathlib.Path(__file__).resolve().parents[1]
SITE = ROOT / "build/site"


class Page(HTMLParser):
    def __init__(self, file):
        super().__init__()
        self.file = file
        self.ids = set()
        self.links = []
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
        for key in ("href", "src"):
            if key in attrs:
                self.links.append(attrs[key])


def main():
    copies = json.loads((ROOT / "site/copy.json").read_text())
    assert set(copies["en"]) == set(copies["zh"]), "Translation keys differ"
    pages = {path.resolve(): Page(path) for path in SITE.rglob("*.html")}
    assert len(pages) == 2
    link_count = 0
    for path, page in pages.items():
        assert page.lang in ("en", "zh-CN") and page.headings == 1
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
    print(f"Checked {len(pages)} language pages, {link_count} local URLs, semantic landmarks and translation parity.")


if __name__ == "__main__":
    main()
