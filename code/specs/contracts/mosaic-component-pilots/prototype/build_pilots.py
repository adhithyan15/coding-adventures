#!/usr/bin/env python3
"""Builds the three pilot Warrant files from readable templates.

Why a builder: Warrant v1 has no text literal (VER04l is specified, not
implemented), so text must be written as b"hex".  A hand-typed hex digit is
exactly the kind of typo UI94 R1 forbids, so the templates write text as
<<text>> and this script emits   b"hex"   plus a trailing
  -- [VER04l] t"text"
comment that mosaic-component-pilots/prototype/check_pilots.py re-checks against the hex.  When VER04l
lands the hex goes away and the t"..." form is the source.
"""
import pathlib
import re

ESC = re.compile(r'\\(u\{([0-9a-fA-F]{1,6})\}|n|r|t|0|\\|")')

def decode(text: str) -> bytes:
    def sub(m):
        if m.group(2):
            return chr(int(m.group(2), 16))
        return {"n": "\n", "r": "\r", "t": "\t", "0": "\0", "\\": "\\", '"': '"'}[m.group(1)]
    return ESC.sub(sub, text).encode("utf-8")

MARK = re.compile(r"<<(.*?)>>")

def expand(template: str) -> str:
    out = []
    for line in template.split("\n"):
        texts = MARK.findall(line)
        if texts and not line.lstrip().startswith("--"):
            line = MARK.sub(lambda m: f'b"{decode(m.group(1)).hex()}"', line)
            line += "  -- [VER04l] " + ", ".join(f't"{t}"' for t in texts)
        out.append(line.rstrip())
    return "\n".join(out)

# Each pilot lives at code/specs/contracts/<dir>/<dir>.warrant, the layout the
# repository's Warrant sweep requires (warrant-grammar tests/v0_compat.rs).
PILOT_FILES = {
    "Button": "mosaic-pilot-button/mosaic-pilot-button.warrant",
    "SegmentedControl": "mosaic-pilot-segmented-control/mosaic-pilot-segmented-control.warrant",
    "Accordion": "mosaic-pilot-accordion/mosaic-pilot-accordion.warrant",
}


if __name__ == "__main__":
    here = pathlib.Path(__file__).resolve().parent
    for name in ("Button", "SegmentedControl", "Accordion"):
        src = (here / "templates" / (name + ".warrant.in")).read_text(encoding="utf-8")
        (here.parent.parent / PILOT_FILES[name]).write_text(expand(src), encoding="utf-8", newline="\n")
        print("wrote", name + ".warrant")
