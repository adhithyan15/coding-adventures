"""Optional full-arena parity audit against the independent Python HWEB00 parser.

Compiles a tiny streaming Swift adapter in a temporary directory, then compares
the 14 shared documents and 5,000 deterministic generated inputs. This is an
opt-in audit and is deliberately outside BUILD.
"""

from __future__ import annotations

import json
import os
import random
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
PACKAGE = HERE.parent
ROOT = PACKAGE.parents[3]
PYTHON_SRC = ROOT / "code/packages/python/historical-web/src"
FIXTURE = ROOT / "code/specs/fixtures/historical-web-v1/vectors.json"
SEED = 0x48454218


def python_arena(source: str) -> dict[str, object]:
    """Flatten the independent Python tree into the public Swift arena shape."""
    from historical_web.html_tags_1992 import Element, parse_html_tags_1992

    nodes: list[dict[str, object]] = []
    attributes: list[dict[str, object]] = []

    def siblings(items: list[object], parent: int) -> int:
        first = previous = -1
        for item in items:
            index = len(nodes)
            if first < 0:
                first = index
            if previous >= 0:
                nodes[previous]["next_sibling_index"] = index
            previous = index
            if isinstance(item, str):
                nodes.append(
                    {
                        "kind": "text",
                        "parent_index": parent,
                        "first_child_index": -1,
                        "next_sibling_index": -1,
                        "tag": None,
                        "text": item,
                        "first_attribute_index": -1,
                        "attribute_count": 0,
                    }
                )
                continue
            if not isinstance(item, Element):
                raise TypeError(f"unexpected Python HWEB node: {type(item)!r}")
            first_attr = len(attributes) if item.attributes else -1
            attributes.extend(
                {"name": name, "value": value}
                for name, value in item.attributes.items()
            )
            nodes.append(
                {
                    "kind": "element",
                    "parent_index": parent,
                    "first_child_index": -1,
                    "next_sibling_index": -1,
                    "tag": item.tag,
                    "text": None,
                    "first_attribute_index": first_attr,
                    "attribute_count": len(item.attributes),
                }
            )
            nodes[index]["first_child_index"] = siblings(item.children, index)
        return first

    roots = parse_html_tags_1992(source)
    first_root = siblings(roots, -1)
    return {
        "nodes": nodes,
        "attributes": attributes,
        "root_count": len(roots),
        "first_root": first_root,
    }


def documents() -> list[str]:
    fixture = json.loads(FIXTURE.read_text(encoding="utf-8"))
    result = [case["source"] for case in fixture["html-tags-1992"]]
    result.append(
        bytes.fromhex(fixture["exchanges"][0]["response_hex"]).decode("ascii")
    )
    if len(result) != 14:
        raise SystemExit(f"expected 14 shared documents, found {len(result)}")
    return result


def generated() -> list[str]:
    rng = random.Random(SEED)
    result = [
        "<!-- comment <P> -->left",
        "<XMP>&lt;\r\n</xMp><LISTING>a&amp;b</LISTING>",
        "<PLAINTEXT>literal &amp; </plaintext>",
        "<A HREF=/first HREF=/second NAME TYPE='' TYPE=x>anchor</A>",
        "<A HREF=/kept TYPE='unfinished>fallback",
        "é水😀 &amp;lt; <TITLE>nested <A HREF=/x>scopes</TITLE>",
        "<UL><LI>one<DL><DT>term<DD>definition</DL><LI>two</UL>",
        "<!-- unterminated <P> text",
        "<!DOCTYPE html><P>declaration remains text",
        "<A HREF==x NAME='n' TYPE=t>attribute recovery</A>",
        "e\u0301|é",
        "é|e\u0301",
    ]
    pieces = [
        "text",
        "é水😀",
        "&lt; &amp;lt; &#65; &quot;",
        "<P>",
        "<LI>",
        "</LI>",
        "<UL>",
        "</UL>",
        "<MENU>",
        "</MENU>",
        "<DIR>",
        "</DIR>",
        "<DL>",
        "<DT>",
        "<DD>",
        "</DL>",
        "<H1>",
        "</H1>",
        "<A HREF=/x NAME='n' TYPE=t>",
        "<A HREF==x>",
        "</A>",
        "<XMP>",
        "</XMP>",
        "<LISTING>",
        "</LISTING>",
        "<PLAINTEXT>",
        "<!-- <P> -->",
        "<future x='>'>",
        "</unknown>",
        "<",
        "<1",
        "<?x?>",
        "&lt;",
        "\r\n",
        "\x00",
        "e\u0301",
        "é",
    ]
    while len(result) < 5000:
        result.append("".join(rng.choice(pieces) for _ in range(rng.randint(1, 9))))
    return result


def wire_encode(source: str) -> str:
    return "".join(f"{ord(char):06x}" for char in source)


def run(command: list[str], payload: str, label: str) -> list[str]:
    try:
        result = subprocess.run(
            command,
            input=payload,
            text=True,
            capture_output=True,
            timeout=180,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        raise SystemExit(f"{label} failed or timed out: {error}") from error
    if result.returncode:
        raise SystemExit(f"{label} exited {result.returncode}: {result.stderr[-3000:]}")
    return result.stdout.splitlines()


def swiftc_path() -> str:
    pinned = Path(
        "/workspace/.coding-adventures-tools/swift-6.3.3/toolchain/usr/bin/swiftc"
    )
    compiler = os.environ.get("SWIFTC") or (
        str(pinned) if pinned.is_file() else shutil.which("swiftc")
    )
    if compiler is None:
        raise SystemExit(
            "Swift 6.3.3 is required (set SWIFTC to its swiftc executable)"
        )
    version = run([compiler, "--version"], "", "Swift version check")
    if not version or "Swift version 6.3.3" not in version[0]:
        raise SystemExit(
            f"expected Swift 6.3.3, found {version[0] if version else 'no version'}"
        )
    return compiler


ADAPTER = r"""import Foundation
while let line = readLine() {
    var scalars = String.UnicodeScalarView()
    var index = line.startIndex
    while index < line.endIndex {
        let end = line.index(index, offsetBy: 6)
        guard end <= line.endIndex,
              let value = UInt32(line[index..<end], radix: 16),
              let scalar = Unicode.Scalar(value) else { fatalError("invalid scalar wire input") }
        scalars.append(scalar)
        index = end
    }
    let document = parseHtmlTags1992(String(scalars))
    let nodes: [[String: Any]] = document.nodes.map { node in
        ["kind": node.kind == .text ? "text" : "element",
         "parent_index": node.parentIndex, "first_child_index": node.firstChildIndex,
         "next_sibling_index": node.nextSiblingIndex, "tag": node.tag ?? NSNull(),
         "text": node.text ?? NSNull(), "first_attribute_index": node.firstAttributeIndex,
         "attribute_count": node.attributeCount]
    }
    let attributes: [[String: Any]] = document.attributes.map { attribute in
        ["name": attribute.name, "value": attribute.value ?? NSNull()]
    }
    let output: [String: Any] = ["nodes": nodes, "attributes": attributes,
                                 "root_count": document.rootCount, "first_root": document.firstRoot]
    let data = try! JSONSerialization.data(withJSONObject: output, options: [.sortedKeys])
    print(String(data: data, encoding: .utf8)!)
}
"""


def main() -> None:
    sys.path.insert(0, str(PYTHON_SRC))
    compiler = swiftc_path()
    optimization = os.environ.get("SWIFT_OPTIMIZATION", "optimized").lower()
    if optimization not in {"normal", "optimized"}:
        raise SystemExit("SWIFT_OPTIMIZATION must be 'normal' or 'optimized'")
    compiler_flags = ["-O"] if optimization == "optimized" else []
    sources = sorted((PACKAGE / "Sources/HistoricalWeb").glob("*.swift"))
    if not sources:
        raise SystemExit("Swift HistoricalWeb source files were not found")
    cases = documents() + generated()
    with tempfile.TemporaryDirectory(prefix="hweb19-parity-") as temporary:
        temp = Path(temporary)
        adapter = temp / "main.swift"
        adapter.write_text(ADAPTER, encoding="utf-8")
        executable = temp / "hweb-parity-worker"
        run(
            [
                compiler,
                *compiler_flags,
                *map(str, sources),
                str(adapter),
                "-o",
                str(executable),
            ],
            "",
            "Swift compilation",
        )
        payload = "".join(wire_encode(case) + "\n" for case in cases)
        actual = run([str(executable)], payload, "Swift parity worker")
    if len(actual) != len(cases):
        raise SystemExit(
            f"Swift worker returned {len(actual)} lines for {len(cases)} inputs"
        )
    for index, (source, line) in enumerate(zip(cases, actual, strict=True)):
        expected = python_arena(source)
        try:
            decoded = json.loads(line)
        except json.JSONDecodeError as error:
            raise SystemExit(f"invalid Swift JSON at case {index}: {error}") from error
        if decoded != expected:
            raise SystemExit(
                f"HWEB00 parity mismatch at case {index}: {source!r}\n"
                f"expected={expected!r}\nactual={decoded!r}"
            )
    print(
        f"HWEB19 parity matched={len(cases)} seed=0x{SEED:08x} "
        f"optimization={optimization}"
    )


if __name__ == "__main__":
    main()
