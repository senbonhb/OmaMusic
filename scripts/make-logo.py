#!/usr/bin/env python3
"""Renders assets/logo.txt (one character per pixel) to the SVG and PNG icons.

Needs rsvg-convert. The daemon reads the same grid for its tray icon.
"""
import pathlib
import subprocess

root = pathlib.Path(__file__).resolve().parent.parent
COLOURS = {"k": "#0a0a0a", "w": "#f2f2f2", "o": "#ff4d00", "p": "#ff2e88", "c": "#19d3da", "y": "#ffd400"}
rows = (root / "assets/logo.txt").read_text().split()
size = len(rows)
assert all(len(r) == size for r in rows), "the grid must be square"


def svg(skip=""):
    rects = []
    for y, row in enumerate(rows):
        x = 0
        while x < size:
            end = x
            while end < size and row[end] == row[x]:
                end += 1
            if row[x] != "." and row[x] not in skip:
                rects.append(f'<rect x="{x}" y="{y}" width="{end - x}" height="1" fill="{COLOURS[row[x]]}"/>')
            x = end
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}" '
            f'shape-rendering="crispEdges">\n' + "\n".join(rects) + "\n</svg>\n")


icons = root / "apps/desktop/src-tauri/icons"
(icons / "icon.svg").write_text(svg())
(root / "apps/desktop/src/logo.svg").write_text(svg(skip="k"))
for px, name in [(256, "icon.png"), (512, "icon-512.png")]:
    subprocess.run(["rsvg-convert", "-w", str(px), "-h", str(px), icons / "icon.svg", "-o", icons / name], check=True)
