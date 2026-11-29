"""Fixed-seed differential audit against the independent Python profile."""

from __future__ import annotations

import hashlib
import json
import random
import subprocess
import sys
from pathlib import Path

SEED = 0x14_4845_42
GENERATED_COUNT = 5_000
FRAGMENTS = (
    "plain",
    "<P>",
    "</P>",
    "<A HREF=/x>",
    "</A>",
    "<UL>",
    "<MENU>",
    "</UL>",
    "<LI>",
    "</LI>",
    "<DL>",
    "<DT>",
    "<DD>",
    "</DL>",
    "<H1>",
    "</H2>",
    "<TITLE>title</TITLE>",
    "<!-- comment -->",
    "<!-- open",
    "<unknown>",
    "</unknown>",
    "<1",
    "<A HREF=>",
    "<A HREF==x>",
    "<A NAME='n' TYPE=up>label</A>",
    '<A HREF="quoted" href=ignored>',
    "&lt; &gt; &amp; &amp;lt;",
    "&unknown;",
    "<XMP>raw <b> &amp; </xmp>",
    "<LISTING>raw 水</LISTING>",
    "<PLAINTEXT>raw🛰",
    "α",
    "水",
    "🛰",
    "\r\n",
    "\x00",
    "<ADDRESS>",
    "</ADDRESS>",
    "<H3>",
    "</H3>",
)


def repo_root(start: Path) -> Path:
    for candidate in (start, *start.parents):
        if (candidate / "code/specs/fixtures/historical-web-v1/vectors.json").is_file():
            return candidate
    raise RuntimeError(f"repository root not found above {start}")


def canonical(nodes: list[object]) -> list[object]:
    result: list[object] = []
    for node in nodes:
        if isinstance(node, str):
            result.append(node)
        else:
            result.append(
                {
                    "tag": node.tag,
                    "attributes": node.attributes,
                    "children": canonical(node.children),
                }
            )
    return result


def main() -> int:
    package = Path(__file__).resolve().parents[1]
    root = repo_root(package)
    sys.path.insert(0, str(root / "code/packages/python/historical-web/src"))
    from historical_web import parse_html_tags_1992

    fixture = json.loads(
        (root / "code/specs/fixtures/historical-web-v1/vectors.json").read_text(
            encoding="utf-8"
        )
    )
    html = fixture["html-tags-1992"]
    exchanges = fixture["exchanges"]
    if len(html) != 13 or len(exchanges) != 1:
        raise RuntimeError("shared historical Web fixture has unexpected cardinality")
    shared = [entry["source"] for entry in html]
    shared.extend(
        bytes.fromhex(entry["response_hex"]).decode("ascii") for entry in exchanges
    )
    rng = random.Random(SEED)
    generated = [
        "".join(rng.choice(FRAGMENTS) for _ in range(rng.randint(1, 12)))
        for _ in range(GENERATED_COUNT)
    ]
    sources = shared + generated
    blob = "\n".join(source.encode("utf-8").hex() for source in sources) + "\n"
    completed = subprocess.run(
        [
            "elixir",
            "-r",
            "lib/coding_adventures/historical_web.ex",
            "tests/parity_adapter.exs",
        ],
        cwd=package,
        input=blob.encode("ascii"),
        capture_output=True,
        check=False,
        timeout=120,
    )
    if completed.returncode:
        raise RuntimeError(
            f"Elixir adapter exited {completed.returncode}: {completed.stderr.decode('utf-8', errors='replace')[:2000]}"
        )
    lines = completed.stdout.splitlines()
    if len(lines) != len(sources):
        raise RuntimeError(
            f"Elixir returned {len(lines)} trees for {len(sources)} sources"
        )
    for i, (source, line) in enumerate(zip(sources, lines, strict=True)):
        actual = json.loads(line)
        expected = canonical(parse_html_tags_1992(source))
        if actual != expected:
            raise AssertionError(
                f"parity mismatch seed={SEED} item={i} source={source!r}\nPython={expected!r}\nElixir={actual!r}"
            )
    digest = hashlib.sha256(
        "\n".join(s.encode("utf-8").hex() for s in sources).encode("ascii")
    ).hexdigest()
    print(
        f"PASS Python/Elixir HTML parity: {len(shared)} shared + {len(generated)} generated = {len(sources)} documents, seed={SEED}, corpus_sha256={digest}, Python={sys.version.split()[0]}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
