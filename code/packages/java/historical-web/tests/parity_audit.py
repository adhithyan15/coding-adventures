"""Optional deterministic Python/Java tree parity audit; excluded from BUILD."""

from __future__ import annotations

import base64
import json
import os
import random
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
PACKAGE = HERE.parent
ROOT = PACKAGE.parents[3]
sys.path.insert(0, str(ROOT / "code/packages/python/historical-web/src"))


def python_tree(node: object) -> object:
    from historical_web.html_tags_1992 import Element

    if isinstance(node, str):
        return node
    assert isinstance(node, Element)
    return {
        "tag": node.tag,
        "attributes": node.attributes,
        "children": [python_tree(child) for child in node.children],
    }


def python_mode() -> int:
    from historical_web.html_tags_1992 import parse_html_tags_1992

    for line in sys.stdin:
        source = base64.b64decode(line.rstrip("\r\n"), validate=True).decode(
            "utf-8", errors="strict"
        )
        print(
            json.dumps(
                [python_tree(node) for node in parse_html_tags_1992(source)],
                ensure_ascii=False,
            )
        )
    return 0


def sources() -> list[str]:
    fixture = json.loads(
        (ROOT / "code/specs/fixtures/historical-web-v1/vectors.json").read_text(
            encoding="utf-8"
        )
    )
    values = [case["source"] for case in fixture["html-tags-1992"]]
    values += ["<TITLE>Hi</TITLE><P>See <A HREF=/b>B</A>"] * len(fixture["exchanges"])
    rng = random.Random(0x48454211)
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
        "</A>",
        "<A HREF=>",
        "<A HREF==x>",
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
    for _ in range(5000):
        values.append("".join(rng.choice(pieces) for _ in range(rng.randint(1, 9))))
    return values


def run(
    command: list[str],
    payload: str,
    env: dict[str, str],
    label: str,
    cwd: Path | None = None,
) -> list[str]:
    try:
        result = subprocess.run(
            command,
            input=payload,
            text=True,
            capture_output=True,
            timeout=180,
            env=env,
            check=False,
            cwd=cwd,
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


def main() -> int:
    if len(sys.argv) == 2 and sys.argv[1] == "--python":
        return python_mode()
    corpus = sources()
    payload = "".join(
        base64.b64encode(source.encode("utf-8")).decode("ascii") + "\n"
        for source in corpus
    )
    env = os.environ.copy()
    java = env.get("GRADLE", "gradle")
    python = env.get("PYTHON", sys.executable)
    actual = run(
        [
            java,
            "--no-daemon",
            "--no-build-cache",
            "--max-workers=1",
            "-q",
            "parityAdapter",
        ],
        payload,
        env,
        "Java",
        PACKAGE,
    )
    expected = run(
        [python, str(Path(__file__).resolve()), "--python"], payload, env, "Python"
    )
    if len(actual) != len(corpus) or len(expected) != len(corpus):
        raise SystemExit(
            f"line count mismatch: corpus={len(corpus)} Java={len(actual)} Python={len(expected)}"
        )
    for index, (python_line, java_line) in enumerate(
        zip(expected, actual, strict=True)
    ):
        if json.loads(python_line) != json.loads(java_line):
            raise SystemExit(
                f"tree mismatch at case {index}: {corpus[index]!r}\nPython={python_line}\nJava={java_line}"
            )
    print(
        f"matched={len(corpus)} seed=0x48454211 python={sys.version.split()[0]} java=21 target=Java HWEB00"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
