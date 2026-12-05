#!/usr/bin/env python3
"""Validate the static drawing grammar used by generated Books figures.

This is a recognizer, not a sanitizer. Accepted bytes go to the converter
unchanged. Resource-loading elements, CSS and foreign XML have no production
use here; reject them rather than trying to erase their dangerous spellings.
The Linux native sandbox independently confines the decoder's entire process.
"""

from __future__ import annotations

import math
import os
import re
import stat
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

MAX_BYTES = 256 * 1024
MAX_NODES = 2048
MAX_DEPTH = 8
MAX_EXTENT = 4096
MAX_NUMBER = 1_000_000
NAMESPACE = "http://www.w3.org/2000/svg"
NUMBER = r"[+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?"
NUMERIC = re.compile(NUMBER)
PATH_TOKEN = re.compile(r"[MmLlHhVvCcSsQqTtAaZz]|" + NUMBER)
TRANSFORM = re.compile(r"(matrix|translate|scale|rotate|skewX|skewY)\s*\(([^()]*)\)")
PAINT = {"fill", "stroke"}
ENUMS = {
    "role": {"img"},
    "overflow": {"hidden", "visible"},
    "preserveAspectRatio": {"xMidYMid meet", "none"},
    "text-anchor": {"start", "middle", "end"},
    "fill-rule": {"nonzero", "evenodd"},
    "stroke-linecap": {"butt", "round", "square"},
    "stroke-linejoin": {"miter", "round", "bevel"},
    "font-weight": {"normal", "bold", *(str(value) for value in range(100, 1000, 100))},
}
ATTRIBUTES = {
    "svg": {
        "width",
        "height",
        "viewBox",
        "role",
        "aria-label",
        "x",
        "y",
        "preserveAspectRatio",
        "overflow",
    },
    "title": set(),
    "desc": set(),
    "rect": {"x", "y", "width", "height", "fill", "rx", "stroke", "stroke-width"},
    "line": {
        "x1",
        "x2",
        "y1",
        "y2",
        "stroke",
        "stroke-width",
        "stroke-linecap",
        "fill",
    },
    "circle": {"class", "cx", "cy", "r", "fill"},
    "path": {
        "class",
        "d",
        "fill",
        "fill-rule",
        "stroke",
        "stroke-width",
        "stroke-linecap",
        "stroke-linejoin",
    },
    "g": {"transform"},
    "text": {
        "x",
        "y",
        "font-family",
        "font-size",
        "fill",
        "class",
        "text-anchor",
        "font-weight",
    },
    "tspan": {"x", "y"},
}


def numbers(value: str, count: int | None = None) -> list[float]:
    result = []
    cursor = 0
    for match in NUMERIC.finditer(value):
        if value[cursor : match.start()].strip(" ,\t\r\n"):
            raise ValueError("unsupported numeric syntax")
        number = float(match[0])
        if not math.isfinite(number) or abs(number) > MAX_NUMBER:
            raise ValueError("drawing number exceeds its finite budget")
        result.append(number)
        cursor = match.end()
    if (
        value[cursor:].strip(" ,\t\r\n")
        or not result
        or (count is not None and len(result) != count)
    ):
        raise ValueError("wrong numeric argument count/syntax")
    return result


def path_data(value: str) -> None:
    # Command arities make this local drawing syntax, not arbitrary strings
    # smuggled through an attribute called `d`. Repeated groups are SVG's
    # implicit repeated command; moveto's later pairs are implicit lineto.
    arity = {
        "m": 2,
        "l": 2,
        "h": 1,
        "v": 1,
        "c": 6,
        "s": 4,
        "q": 4,
        "t": 2,
        "a": 7,
        "z": 0,
    }
    command = ""
    arguments: list[str] = []
    cursor = 0

    def finish() -> None:
        if command:
            size = arity[command.lower()]
            if (size == 0 and arguments) or (
                size > 0 and (not arguments or len(arguments) % size)
            ):
                raise ValueError("wrong SVG path command arity")
            if command.lower() == "a":
                for index in range(0, len(arguments), 7):
                    if arguments[index + 3] not in {"0", "1"} or arguments[
                        index + 4
                    ] not in {"0", "1"}:
                        raise ValueError("invalid arc flags")

    for match in PATH_TOKEN.finditer(value):
        if value[cursor : match.start()].strip(" ,\t\r\n"):
            raise ValueError("unsupported SVG path token")
        token = match[0]
        if token.isalpha():
            if not command and token not in {"m", "M"}:
                raise ValueError("SVG path must start with moveto")
            finish()
            command = token
            arguments = []
        else:
            if not command:
                raise ValueError("SVG path number before command")
            numbers(token, 1)
            arguments.append(token)
        cursor = match.end()
    if not command or value[cursor:].strip(" ,\t\r\n"):
        raise ValueError("invalid SVG path")
    finish()


def attribute(name: str, value: str) -> None:
    if name in ENUMS:
        if value not in ENUMS[name]:
            raise ValueError(f"unsupported {name}")
    elif name in PAINT:
        if (
            re.fullmatch(
                r"(?:#[0-9A-Fa-f]{3}(?:[0-9A-Fa-f]{3})?|[A-Za-z]{1,32})", value
            )
            is None
        ):
            raise ValueError("only literal paint colors are supported")
    elif name == "font-family":
        if re.fullmatch(r"[A-Za-z0-9 _,-]{1,256}", value) is None:
            raise ValueError("only plain font-family names are supported")
    elif name == "class":
        if re.fullmatch(r"[A-Za-z0-9 _-]{1,256}", value) is None:
            raise ValueError("invalid drawing class")
    elif name == "aria-label":
        return
    elif name == "d":
        path_data(value)
    elif name == "transform":
        cursor = 0
        for match in TRANSFORM.finditer(value):
            if value[cursor : match.start()].strip():
                raise ValueError("unsupported transform syntax")
            size = len(numbers(match[2]))
            allowed = {
                "matrix": {6},
                "translate": {1, 2},
                "scale": {1, 2},
                "rotate": {1, 3},
                "skewX": {1},
                "skewY": {1},
            }
            if size not in allowed[match[1]]:
                raise ValueError("wrong transform arity")
            cursor = match.end()
        if cursor == 0 or value[cursor:].strip():
            raise ValueError("unsupported transform")
    elif name == "viewBox":
        values = numbers(value, 4)
        if values[2] <= 0 or values[3] <= 0:
            raise ValueError("viewBox needs positive dimensions")
    else:
        number = numbers(value, 1)[0]
        if (
            name in {"width", "height", "r", "rx", "stroke-width", "font-size"}
            and number < 0
        ):
            raise ValueError(f"negative {name}")


def validate_svg(data: bytes) -> None:
    if len(data) > MAX_BYTES:
        raise ValueError("SVG exceeds 256 KiB")
    text = data.decode("utf-8-sig")
    # Ban declarations before Expat sees them: even an entirely internal DTD
    # can amplify a tiny input into a huge tree. Decoding first also prevents
    # UTF-16 spellings from bypassing a byte-oriented declaration search.
    if "<!DOCTYPE" in text.upper() or "<!ENTITY" in text.upper():
        raise ValueError("DTD/entity declarations are unsupported")
    if (
        text.startswith("<?xml")
        and re.match(
            r"""<\?xml version=["']1\.0["'](?: encoding=["']UTF-8["'])?\s*\?>""", text
        )
        is None
    ):
        raise ValueError("only UTF-8 XML 1.0 is supported")
    parser = ET.XMLPullParser(events=("start", "end", "start-ns", "pi"))
    stack: list[str] = []
    nodes = 0
    # Drain events between small feeds; do not build an unbounded tree and
    # only afterwards discover that the input exceeds the depth/node budget.
    for offset in range(0, len(text), 4096):
        parser.feed(text[offset : offset + 4096])
        for event, element in parser.read_events():
            if event == "pi":
                raise ValueError("processing instructions are unsupported")
            if event == "start-ns":
                if element != ("", NAMESPACE):
                    raise ValueError("foreign/prefixed namespaces are unsupported")
                continue
            if event == "end":
                stack.pop()
                element.clear()
                continue
            nodes += 1
            if nodes > MAX_NODES or len(stack) >= MAX_DEPTH:
                raise ValueError("SVG exceeds node/depth budget")
            prefix = "{" + NAMESPACE + "}"
            if (
                not element.tag.startswith(prefix)
                or element.tag[len(prefix) :] not in ATTRIBUTES
            ):
                raise ValueError(f"unsupported SVG element {element.tag}")
            tag = element.tag[len(prefix) :]
            if not stack:
                if tag != "svg":
                    raise ValueError("root must be SVG")
                for dimension in ("width", "height"):
                    extent = numbers(element.attrib.get(dimension, ""), 1)[0]
                    if not 0 < extent <= MAX_EXTENT:
                        raise ValueError(
                            "root extent exceeds its positive 4096-unit budget"
                        )
            elif stack[-1] in {"title", "desc", "path", "rect", "circle", "line"} or (
                stack[-1] in {"text", "tspan"} and tag != "tspan"
            ):
                raise ValueError("unsupported SVG element nesting")
            if element.attrib.keys() - ATTRIBUTES[tag]:
                raise ValueError(
                    f"unsupported {tag} attribute(s): {sorted(element.attrib.keys() - ATTRIBUTES[tag])}"
                )
            for name, value in element.attrib.items():
                attribute(name, value)
            stack.append(tag)
    parser.close()
    if nodes == 0:
        raise ValueError("empty SVG")


def validate_file(path: Path) -> None:
    path = path.absolute()
    # A prior native invocation could have changed its writable figure tree.
    # Refuse linked ancestors as well as a linked final file before any host
    # read, then verify the opened fd is regular and bounded. Native children
    # are terminated before this driver advances to the next input.
    if any(component.is_symlink() for component in (path, *path.parents)):
        raise ValueError("SVG must not contain symlink components")
    fd = os.open(
        path, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0)
    )
    if not stat.S_ISREG(os.fstat(fd).st_mode):
        os.close(fd)
        raise ValueError("SVG must be a regular file")
    with os.fdopen(fd, "rb") as stream:
        validate_svg(stream.read(MAX_BYTES + 1))


if __name__ == "__main__":
    try:
        if len(sys.argv) != 2:
            raise ValueError("usage: book_svg_policy.py <figure.svg>")
        validate_file(Path(sys.argv[1]))
    except (OSError, ValueError, ET.ParseError) as error:
        print(f"unsupported Books SVG {sys.argv[1:]}: {error}", file=sys.stderr)
        sys.exit(1)
