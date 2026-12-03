"""Regenerate the committed binary icons from the SVG masters in assets/logo/.

    python assets/tools/make_icons.py

Thin wrapper around the Rust tool (same rasteriser as the app, resvg):

    cargo run -p visusys-assets --example make_icons

Writes
  assets/visusys.ico          16/20/24/32/40/48/64 (32-bit BMP) + 256 (PNG) - application icon
  assets/visusys-command.ico  16/32 (32-bit BMP)                          - CODESYS toolbar command
  assets/logo/visusys-256.png
  assets/logo/banner.png      1280x320 README banner
The two .ico file names are fixed: the installer embeds them.
"""
import os
import subprocess
import sys


def main():
    repo = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    cmd = ["cargo", "run", "--quiet", "-p", "visusys-assets", "--example", "make_icons"]
    sys.exit(subprocess.call(cmd, cwd=repo))


if __name__ == "__main__":
    main()
