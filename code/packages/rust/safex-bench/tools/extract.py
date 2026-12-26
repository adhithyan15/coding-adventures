#!/usr/bin/env python3
"""Pull the patterns the benchmark needs out of the corpora.

Run as `python3 -I tools/extract.py CORPORA OUT`. The corpora are untrusted
data: this only parses JSON lines and runs the shape detectors below over the
pattern text. Nothing from a corpus is executed. OUT holds corpus patterns, so
it belongs outside the repository and is never committed.

Sets written:
  fse18-npm, fse18-pypi   the FSE'18 unique patterns, in a seeded order
  uuid, ipv4, ...         hand-written whole-value validators of one format,
                          from Lingua Franca (anchored at both ends)
"""
import json
import pathlib
import random
import re
import sys

D = r"(?:\\d|\[0-9\])"
OCTET = D + r"\{1,3\}"
HEX = r"\[(?:0-9a-f|a-f0-9|0-9a-fA-F|a-fA-F0-9|0-9A-Fa-f|A-Fa-f0-9|\\da-f|\\da-fA-F|0-9A-F|A-F0-9)\]"
NUM = r"(?:\\d\+|\[0-9\]\+|\(\?:0\|\[1-9\]\\d\*\)|\(0\|\[1-9\]\\d\*\)|0\|\[1-9\]\\d\*)"

DETECTORS = {
    "uuid": lambda p: re.search(r"\{8\}.{0,40}\{4\}.{0,80}\{12\}", p),
    "ipv4": lambda p: len(re.findall(OCTET, p)) >= 4 or "25[0-5]" in p,
    "hex_colour": lambda p: re.search(r"#\(?(?:\?:)?" + HEX + r"\{", p),
    "full_date": lambda p: re.search(
        D + r"\{4\}\)?-\(?(?:\?:)?" + D + r"\{2\}\)?-\(?(?:\?:)?" + D + r"\{2\}", p
    )
    and ":" not in p.replace("(?:", ""),
    "semver": lambda p: re.search(NUM + r"\)?\\\.\(?" + NUM + r"\)?\\\.\(?" + NUM, p)
    and len(re.findall(r"\\\.", p)) <= 6,
    "email": lambda p: "@" in p and re.search(r"\\\.", p) and re.search(r"\\w|\[a-z|\[A-Z|\[\^@", p),
}


def lines(path):
    with open(path, encoding="utf-8", errors="replace") as handle:
        for line in handle:
            try:
                record = json.loads(line)
            except ValueError:
                continue
            pattern = record.get("pattern") if isinstance(record, dict) else None
            if isinstance(pattern, str) and 0 < len(pattern) < 2000:
                try:
                    pattern.encode("utf-8")
                except UnicodeEncodeError:
                    continue
                yield pattern


def anchored(pattern):
    return pattern.startswith("^") and pattern.endswith("$") and not pattern.endswith("\\$")


def main(corpora, out):
    corpora = pathlib.Path(corpora)
    fse = corpora / "fse18-redos" / "x" / "patterns"
    lingua = next(corpora.glob("linguafranca/x/*/data/production-regexes/uniq-regexes-8.json"))
    counts = {}
    with open(out, "w", encoding="utf-8") as sink:

        def write(name, pattern):
            counts[name] = counts.get(name, 0) + 1
            sink.write(json.dumps({"set": name, "pattern": pattern}) + "\n")

        for ecosystem in ("npm", "pypi"):
            found = list(lines(fse / f"{ecosystem}-uniquePatterns.json"))
            random.Random(20261223).shuffle(found)
            for pattern in found:
                write(f"fse18-{ecosystem}", pattern)
        for pattern in lines(lingua):
            if not anchored(pattern):
                continue
            for name, detect in DETECTORS.items():
                if detect(pattern):
                    write(name, pattern)
    for name in sorted(counts):
        print(name, counts[name], file=sys.stderr)


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("usage: python3 -I extract.py CORPORA_DIR OUT_FILE")
    main(sys.argv[1], sys.argv[2])
