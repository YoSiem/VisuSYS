"""Render the design review sheets to docs/design/preview/.

    python assets/tools/contact_sheet.py

Runs the Rust review tools (production rasteriser, real pixel sizes):

    cargo run -p visusys-assets --example contact_sheet   # icons, logo, theme swatches, confusable sets
    cargo run -p visusys-assets --example app_mock        # main-window wireframes (SVG + PNG)
    cargo run -p visusys-assets --example contrast_report # Markdown contrast table
"""
import os
import subprocess
import sys


def main():
    repo = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    for example in ("contact_sheet", "app_mock", "contrast_report"):
        rc = subprocess.call(["cargo", "run", "--quiet", "-p", "visusys-assets", "--example", example], cwd=repo)
        if rc:
            sys.exit(rc)


if __name__ == "__main__":
    main()
