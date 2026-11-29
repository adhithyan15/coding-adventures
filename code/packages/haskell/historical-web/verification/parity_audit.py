"""Optional deterministic parity audit against the Python HWEB00 reference.

This is intentionally outside BUILD. It compiles one Haskell line worker in a
temporary directory, sends 14 shared documents and 5,000 deterministic inputs
through that persistent process, and compares the complete flat tree arena.
"""

from __future__ import annotations

import json
import os
import random
import shutil
import subprocess
import sys
import tempfile
from collections.abc import Iterable
from pathlib import Path

HERE = Path(__file__).resolve().parent
PACKAGE = HERE.parent
ROOT = PACKAGE.parents[3]
PYTHON_SRC = ROOT / "code/packages/python/historical-web/src"
FIXTURE = ROOT / "code/specs/fixtures/historical-web-v1/vectors.json"
SEED = 0x48454218
sys.path.insert(0, str(PYTHON_SRC))


def _python_arena(source: str) -> dict[str, object]:
    """Flatten the independent Python tree into the Haskell arena contract."""
    from historical_web.html_tags_1992 import Element, parse_html_tags_1992

    nodes: list[dict[str, object]] = []
    attributes: list[dict[str, object]] = []

    def append_siblings(items: list[object], parent_index: int) -> int:
        first = -1
        previous = -1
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
                        "parent_index": parent_index,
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
            first_attribute = len(attributes) if item.attributes else -1
            attributes.extend(
                {"name": name, "value": value}
                for name, value in item.attributes.items()
            )
            nodes.append(
                {
                    "kind": "element",
                    "parent_index": parent_index,
                    "first_child_index": -1,
                    "next_sibling_index": -1,
                    "tag": item.tag,
                    "text": None,
                    "first_attribute_index": first_attribute,
                    "attribute_count": len(item.attributes),
                }
            )
            child_first = append_siblings(item.children, index)
            nodes[index]["first_child_index"] = child_first
        return first

    roots = parse_html_tags_1992(source)
    first_root = append_siblings(roots, -1)
    return {
        "nodes": nodes,
        "attributes": attributes,
        "root_count": len(roots),
        "first_root": first_root,
    }


def _shared_documents() -> list[str]:
    fixture = json.loads(FIXTURE.read_text(encoding="utf-8"))
    documents = [case["source"] for case in fixture["html-tags-1992"]]
    # The exchange vector embeds the other shared baseline HTML response.
    exchange = fixture["exchanges"][0]
    documents.append(bytes.fromhex(exchange["response_hex"]).decode("ascii"))
    if len(documents) != 14:
        raise SystemExit(f"expected 14 shared documents, found {len(documents)}")
    return documents


def _generated_sources() -> list[str]:
    """Make 5,000 deterministic edge-heavy examples, including focused cases."""
    rng = random.Random(SEED)
    focused = [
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
    ]
    result = list(focused)
    while len(result) < 5000:
        result.append("".join(rng.choice(pieces) for _ in range(rng.randint(1, 9))))
    return result


def _wire_encode(source: str) -> str:
    """Encode every input character as exactly six hexadecimal codepoint digits."""
    return "".join(f"{ord(character):06x}" for character in source)


def _run(command: list[str], payload: str, label: str) -> list[str]:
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
        raise SystemExit(
            f"{label} parity command failed or timed out: {error}"
        ) from error
    if result.returncode != 0:
        raise SystemExit(
            f"{label} parity command exited {result.returncode}: {result.stderr[-3000:]}"
        )
    return result.stdout.splitlines()


def _compile_worker(temporary: Path) -> Path:
    source = PACKAGE / "src/HistoricalWeb.hs"
    adapter = HERE / "ParityAdapter.hs"
    if not source.is_file():
        raise SystemExit(f"Haskell source not found: {source}")
    pinned_ghc = Path("/workspace/.coding-adventures-tools/ghc-9.4.8/bin/ghc")
    ghc = os.environ.get("GHC") or (
        str(pinned_ghc) if pinned_ghc.is_file() else shutil.which("ghc")
    )
    if ghc is None:
        raise SystemExit("GHC 9.4.8 is required (set GHC to its executable)")
    version = _run([ghc, "--numeric-version"], "", "GHC version")[0]
    if version != "9.4.8":
        raise SystemExit(f"expected pinned GHC 9.4.8, found {version}")
    executable = temporary / "hweb-parity-worker"
    _run(
        [
            ghc,
            "-O1",
            "-outputdir",
            str(temporary),
            "-i" + str(source.parent),
            "-o",
            str(executable),
            str(adapter),
        ],
        "",
        "GHC compilation",
    )
    return executable


def _run_worker(executable: Path, sources: Iterable[str]) -> list[str]:
    payload = "".join(_wire_encode(source) + "\n" for source in sources)
    return _run([str(executable)], payload, "Haskell worker")


def _minimize(executable: Path, source: str) -> str:
    """Greedily remove source spans while retaining this exact mismatch."""

    def still_mismatches(candidate: str) -> bool:
        actual = _run_worker(executable, [candidate])
        expected = json.dumps(_python_arena(candidate), ensure_ascii=True)
        return len(actual) == 1 and json.loads(actual[0]) != json.loads(expected)

    current = source
    granularity = 2
    while current:
        span = (len(current) + granularity - 1) // granularity
        for start in range(0, len(current), span):
            candidate = current[:start] + current[start + span :]
            if still_mismatches(candidate):
                current = candidate
                granularity = max(2, granularity - 1)
                break
        else:
            if granularity >= len(current):
                break
            granularity = min(len(current), granularity * 2)
    return current


def main() -> int:
    sources = _shared_documents() + _generated_sources()
    with tempfile.TemporaryDirectory(prefix="hweb18-parity-") as directory:
        executable = _compile_worker(Path(directory))
        actual_lines = _run_worker(executable, sources)
        if len(actual_lines) != len(sources):
            raise SystemExit(
                f"line-count mismatch: inputs={len(sources)} Haskell={len(actual_lines)}"
            )
        for index, (source, actual_line) in enumerate(
            zip(sources, actual_lines, strict=True)
        ):
            expected = _python_arena(source)
            actual = json.loads(actual_line)
            if actual != expected:
                minimal = _minimize(executable, source)
                minimized_actual = _run_worker(executable, [minimal])[0]
                minimized_expected = json.dumps(
                    _python_arena(minimal), ensure_ascii=True
                )
                raise SystemExit(
                    "HWEB00 parity mismatch\n"
                    f"case={index} source={source!r}\n"
                    f"minimized={minimal!r}\n"
                    f"Python={minimized_expected}\nHaskell={minimized_actual}"
                )
    print(
        f"matched=5014 shared_documents=14 generated=5000 seed=0x{SEED:08x} "
        f"python={sys.version.split()[0]} ghc=9.4.8 target=Haskell HWEB00"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
