# Website

Backplane's website: the home page, downloads, and the web edition of the [user handbook](../docs/handbook/README.md).

`just website` builds it into `target/website`. It needs Python 3, `pdftocairo` from Poppler, and the [tools for the handbook's PDF](../docs/handbook/README.md#building-the-pdf), and fails if a link between pages is broken. To look at it:

```bash
python3 -m http.server 8321 --bind 127.0.0.1 --directory target/website
```

- `pages/` has the home and download pages, and `template.html` what surrounds every page.
- `build.py` turns each handbook chapter into a page, through `handbook.lua`. Change the text in `docs/handbook`, not here.
- `style.css` carries over the manager's colours, tabs and fonts from `manager/ui/theme.slint`.

Links are relative, so the site works at any address. The Website workflow builds it for pull requests, and publishes `main` to GitHub Pages. The repository's Pages source has to be set to GitHub Actions for that.

When there is a release, replace the "Not ready yet" entry in `pages/download.html` with a link to it.
