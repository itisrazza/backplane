# Backplane User Handbook

The manual for people who use Backplane, written as the booklet in the box would have been. It is the source for the PDF and web editions.

1. [Welcome](01-welcome.md)
2. [Before you begin](02-before-you-begin.md)
3. [Getting started](03-getting-started.md)
4. [Everyday use](04-everyday-use.md)
5. [The interrupt menu](05-interrupt-menu.md)
6. [The Backplane manager](06-manager.md)
7. [Environments](07-environments.md)
8. [USB and other devices](08-devices.md)
9. [Networking and security](09-networking.md)
10. [Troubleshooting](10-troubleshooting.md)

Appendices:

- [A. Settings reference](a-settings.md)
- [B. Command reference](b-commands.md)
- [C. Specifications](c-specifications.md)
- [D. Glossary](d-glossary.md)
- [E. Notices](e-notices.md)

## Building the PDF

`just handbook-pdf` builds `target/handbook/backplane-handbook.pdf`, an A5 booklet. It needs [Pandoc](https://pandoc.org) 3 and a TeX Live with pdfLaTeX, latexmk and the `pxfonts`, `titlesec`, `fvextra` and `needspace` packages. On Debian and Ubuntu, `texlive-latex-extra`, `texlive-fonts-recommended`, `texlive-lang-english` and `latexmk` have them.

`pdf/template.tex` sets the page design. `pdf/filter.lua` turns links into page references, notes into ruled boxes, and sizes the tables.

## For editors

- File names give the reading order: the numbered chapters, then the lettered appendices. This page is not part of the book.
- Each file has one top-level heading, its chapter title. Chapter numbers come from the file names, so the text refers to chapters by title.
- Link to other chapters by file name, with an anchor where it helps. Links out of the book use full web addresses, so they work in every edition.
- Notes, tips and cautions are block quotes that open with the word in bold.
- Pictures are in `images/`. The manager's are drawn with sample data by its `screenshot` example, at 800×600 (see [development](https://github.com/itisrazza/backplane/blob/main/docs/development.md)).
- Describe what Backplane does today. Say plainly where something is not finished, and update the page when it is.
