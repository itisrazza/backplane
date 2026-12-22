#!/usr/bin/env python3
"""Builds the website into target/website. Run it with `just website`."""

import re
import shutil
import subprocess
import sys
from dataclasses import dataclass
from html import escape
from html.parser import HTMLParser
from pathlib import Path
from string import Template
from urllib.parse import unquote, urlsplit

SITE = Path(__file__).resolve().parent
REPO = SITE.parent
HANDBOOK = REPO / "docs/handbook"
PDF = REPO / "target/handbook/backplane-handbook.pdf"
OUTPUT = REPO / "target/website"
FONTS = ("NunitoSans-Regular", "NunitoSans-Bold", "NunitoSans-Title")


@dataclass(frozen=True)
class Chapter:
    number: str
    slug: str
    title: str
    body: str
    sections: list[tuple[str, str]]

    @property
    def file(self) -> str:
        return f"{self.slug}.html"

    @property
    def label(self) -> str:
        return f"Chapter {self.number}" if self.number.isdigit() else f"Appendix {self.number}"


def read_chapter(source: Path) -> Chapter:
    html = subprocess.run(
        ["pandoc", "--from", "gfm+smart", "--to", "html5", "--no-highlight", "--wrap=none",
         "--lua-filter", SITE / "handbook.lua", source],
        check=True, capture_output=True, text=True,
    ).stdout
    heading = re.match(r"<h1[^>]*>(.*?)</h1>\n", html)
    if heading is None:
        raise ValueError(f"{source} does not start with a chapter title")
    prefix, slug = source.stem.split("-", 1)
    return Chapter(
        number=prefix.lstrip("0").upper(),
        slug=slug,
        title=heading[1],
        body=html[heading.end():],
        sections=re.findall(r'<h2 id="([^"]+)">(.*?)</h2>', html),
    )


def contents(chapters: list[Chapter], current: Chapter | None) -> str:
    def entry(chapter: Chapter) -> str:
        if chapter != current:
            return f'<li><a href="{chapter.file}"><b>{chapter.number}</b>{chapter.title}</a></li>'
        sections = "".join(f'<li><a href="#{id}">{title}</a></li>' for id, title in chapter.sections)
        nested = f"<ul>{sections}</ul>" if sections else ""
        return (f'<li><a href="{chapter.file}" aria-current="page"><b>{chapter.number}</b>'
                f"{chapter.title}</a>{nested}</li>")

    def group(title: str, entries: list[Chapter]) -> str:
        return f"<h2>{title}</h2><ul>{''.join(map(entry, entries))}</ul>"

    return (group("Chapters", [chapter for chapter in chapters if chapter.number.isdigit()])
            + group("Appendices", [chapter for chapter in chapters if not chapter.number.isdigit()]))


def chapter_page(chapters: list[Chapter], index: int) -> str:
    chapter = chapters[index]
    previous = chapters[index - 1] if index > 0 else None
    following = chapters[index + 1] if index + 1 < len(chapters) else None
    turns = "".join(
        f'<a rel="{rel}" href="{other.file}"><small>{word}</small>{other.title}</a>'
        for rel, word, other in (("prev", "Previous", previous), ("next", "Next", following))
        if other
    )
    return f"""<div class="book">
<main id="main"><article>
<p class="chapter">{chapter.label} <a href="#contents">All chapters</a></p>
<h1>{chapter.title}</h1>
{chapter.body}</article>
<nav class="turns" aria-label="Previous and next chapters">{turns}</nav></main>
<nav class="contents" id="contents" aria-label="Handbook">{contents(chapters, chapter)}</nav>
</div>"""


def handbook_index(chapters: list[Chapter]) -> str:
    return f"""<main id="main" class="band toc">
<h1>User handbook</h1>
<p class="lead">The manual for people who use Backplane, written as the booklet in the box would have been.</p>
<p class="actions"><a class="button" href="{chapters[0].file}">Start reading</a><a href="../backplane-handbook.pdf">Printable PDF</a></p>
<nav class="contents" aria-label="Handbook">{contents(chapters, None)}</nav>
</main>"""


class Page(HTMLParser):
    """Collects what a page links to, and the anchors it offers."""

    def __init__(self, html: str) -> None:
        super().__init__()
        self.links: set[str] = set()
        self.ids: set[str] = set()
        self.feed(html)

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        for name, value in attrs:
            if name in ("href", "src") and value:
                self.links.add(value)
            elif name == "id" and value:
                self.ids.add(value)


def broken_links() -> list[str]:
    pages = {path: Page(path.read_text()) for path in OUTPUT.rglob("*.html")}

    def is_broken(page: Path, link: str) -> bool:
        parts = urlsplit(link)
        if parts.scheme:
            return False
        target = (page.parent / unquote(parts.path)).resolve() if parts.path else page
        if not target.is_file():
            return True
        return bool(parts.fragment) and parts.fragment not in pages[target].ids

    return [f"{path.relative_to(OUTPUT)}: {link}"
            for path, page in sorted(pages.items())
            for link in sorted(page.links) if is_broken(path, link)]


def main() -> None:
    if not PDF.is_file():
        sys.exit(f"{PDF} is missing; `just website` builds it first")

    template = Template((SITE / "template.html").read_text())
    shutil.rmtree(OUTPUT, ignore_errors=True)
    shutil.copytree(HANDBOOK / "images", OUTPUT / "handbook/images")
    for folder in ("fonts", "images"):
        (OUTPUT / folder).mkdir()
    for font in FONTS:
        shutil.copyfile(REPO / f"manager/fonts/{font}.ttf", OUTPUT / f"fonts/{font}.ttf")
    shutil.copyfile(REPO / "manager/images/logo.png", OUTPUT / "images/logo.png")
    subprocess.run(
        ["pdftocairo", "-svg", "-f", "1", "-l", "1", PDF, OUTPUT / "images/handbook-cover.svg"],
        check=True,
    )
    shutil.copyfile(SITE / "style.css", OUTPUT / "style.css")
    shutil.copyfile(PDF, OUTPUT / PDF.name)

    def write(path: str, title: str, description: str, body: str, kind: str) -> None:
        html = template.substitute(
            title=title,
            description=escape(description),
            body=body,
            kind=kind,
            root="../" * path.count("/"),
            download_current=' aria-current="page"' if kind == "download" else "",
            handbook_current=' aria-current="true"' if kind == "handbook" else "",
        )
        (OUTPUT / path).write_text(html)

    write("index.html", "Backplane: old operating systems on newer computers",
          "Backplane runs older operating systems on newer computers, "
          "as if they were native. Windows XP comes first.",
          (SITE / "pages/index.html").read_text(), "home")
    download = Template((SITE / "pages/download.html").read_text())
    write("download.html", "Download Backplane",
          "The source code and handbook for Backplane, and what you need to run it.",
          download.substitute(pdf_size=f"{PDF.stat().st_size / 1000:.0f}&nbsp;KB"), "download")

    sources = sorted(HANDBOOK.glob("[0-9]*.md")) + sorted(HANDBOOK.glob("[a-z]-*.md"))
    chapters = [read_chapter(source) for source in sources]
    write("handbook/index.html", "Backplane user handbook",
          "The manual for people who use Backplane.", handbook_index(chapters), "handbook")
    for index, chapter in enumerate(chapters):
        write(f"handbook/{chapter.file}", f"{chapter.title} – Backplane handbook",
              f"{chapter.label} of the Backplane user handbook: {chapter.title}.",
              chapter_page(chapters, index), "handbook")

    if broken := broken_links():
        sys.exit("Broken links:\n" + "\n".join(broken))
    print(f"Built {len(chapters) + 3} pages in {OUTPUT.relative_to(REPO)}")


if __name__ == "__main__":
    main()
