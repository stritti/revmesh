#!/usr/bin/env python3
"""Build both strategy PDFs from their Markdown and SVG sources."""
from pathlib import Path
import subprocess

from weasyprint import CSS, HTML

ROOT = Path(__file__).resolve().parent
DOWNLOADS = ROOT.parents[1] / "docs" / "public" / "downloads"
LABELS = {
    "de": ("TECHNISCHE STRATEGIE", "Strategieentwurf · Dezember 2026"),
    "en": ("TECHNICAL STRATEGY", "Strategy draft · December 2026"),
}


def main():
    DOWNLOADS.mkdir(parents=True, exist_ok=True)
    layout = CSS(filename=ROOT / "print.css")
    for language, (heading, footer) in LABELS.items():
        source = ROOT / f"reverse-engineering-strategy.{language}.md"
        body = subprocess.check_output(
            ["pandoc", "-f", "markdown", "-t", "html5", source], text=True
        )
        html = (
            f'<!doctype html><html lang="{language}"><head><meta charset="utf-8">'
            f"<title>revmesh | Reverse Engineering ({language.upper()})</title></head>"
            f"<body>{body}</body></html>"
        )
        labels = CSS(string=f"""
            @page {{
                @top-left {{ content: 'REVMESH  /  {heading}' }}
                @bottom-left {{ content: '{footer}' }}
            }}
        """)
        HTML(string=html, base_url=ROOT).write_pdf(
            DOWNLOADS / source.with_suffix(".pdf").name, stylesheets=[layout, labels]
        )


if __name__ == "__main__":
    main()
