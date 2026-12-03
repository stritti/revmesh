# revmesh reverse-engineering strategy

| Language | Markdown source | PDF |
|---|---|---|
| English | [Strategy](reverse-engineering-strategy.en.md) | [PDF](../../docs/public/downloads/reverse-engineering-strategy.en.pdf) |
| Deutsch | [Strategie](reverse-engineering-strategy.de.md) | [PDF](../../docs/public/downloads/reverse-engineering-strategy.de.pdf) |

These papers explain the design and planned work, not the current feature or benchmark status.
Keep both language versions and their SVG labels in sync. The original German diagrams are
in `figures/`; the English versions are in `figures/en/`.

## Rebuild the PDFs

Install [Pandoc](https://pandoc.org/installing.html), DejaVu Sans, and
[WeasyPrint's system dependencies](https://doc.courtbouillon.org/weasyprint/stable/first_steps.html).
With Python 3.10 or later, from the repository root:

```sh
python3 -m venv .venv
. .venv/bin/activate
python -m pip install weasyprint==68.1
python research/strategy/build-pdf.py
```

The script writes both PDFs directly to `docs/public/downloads/`, the only checked-in PDF copies.
VitePress serves them as static assets. After changing either language, rebuild and commit the
corresponding PDF along with its source.
