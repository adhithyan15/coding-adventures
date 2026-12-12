"""Optional deterministic differential audit against the Python reference parser."""

from __future__ import annotations

import hashlib
import json
import os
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
        if (candidate / "code/specs/fixtures/pbt-v1/cases.json").is_file():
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
    html_vectors = fixture.get("html-tags-1992")
    exchanges = fixture.get("exchanges")
    if not isinstance(html_vectors, list) or len(html_vectors) != 13:
        raise RuntimeError("shared fixture must contain all 13 HTML vectors")
    if not isinstance(exchanges, list) or len(exchanges) != 1:
        raise RuntimeError("shared fixture must contain its one HTTP/HTML exchange")
    shared_sources = [entry["source"] for entry in html_vectors]
    shared_sources.extend(
        bytes.fromhex(entry["response_hex"]).decode("ascii") for entry in exchanges
    )
    if len(shared_sources) != 14:
        raise RuntimeError("shared fixture source extraction was incomplete")
    rng = random.Random(SEED)
    generated = [
        "".join(rng.choice(FRAGMENTS) for _ in range(rng.randint(1, 12)))
        for _ in range(GENERATED_COUNT)
    ]
    sources = shared_sources + generated
    source_blob = "\n".join(source.encode("utf-8").hex() for source in sources) + "\n"
    corpus_digest = hashlib.sha256(source_blob.encode("ascii")).hexdigest()
    perl = os.environ.get("PERL", "perl")
    completed = subprocess.run(
        [perl, "-Ilib", "-I../test-bootstrap/lib", "t/parity_adapter.pl"],
        cwd=package,
        input=source_blob.encode("ascii"),
        capture_output=True,
        check=False,
        timeout=120,
    )
    if completed.returncode:
        raise RuntimeError(
            f"Perl parity adapter exited {completed.returncode}: "
            f"{completed.stderr.decode('utf-8', errors='replace')[:2000]}"
        )
    lines = completed.stdout.splitlines()
    if len(lines) != len(sources):
        raise RuntimeError(
            f"Perl returned {len(lines)} trees for {len(sources)} sources"
        )
    for index, (source, line) in enumerate(zip(sources, lines, strict=True)):
        try:
            observed = json.loads(line)
        except (UnicodeDecodeError, json.JSONDecodeError) as error:
            raise RuntimeError(
                f"Perl returned invalid JSON at corpus item {index}: {error}"
            ) from error
        expected = canonical(parse_html_tags_1992(source))
        if observed != expected:
            raise AssertionError(
                f"parity mismatch seed={SEED} item={index} source={source!r}\n"
                f"Python={expected!r}\nPerl={observed!r}"
            )
    print(
        f"PASS Python/Perl HTML parity: {len(shared_sources)} shared + {len(generated)} generated = {len(sources)} documents, seed={SEED}, "
        f"corpus_sha256={corpus_digest}, Python={sys.version.split()[0]}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
