"""Evaluate explicitly annotated corrections within one synthetic encounter."""

import json
from argparse import ArgumentParser
from hashlib import sha256
from pathlib import Path

from .adj import RESERVED_FILES, ROOT, SOURCE_NAME, compile_case, summarize
from .native import replay

ANNOTATION_FILE = "amendments.json"


def compile_episode(case):
    """Preserve every observation, then let ADJ resolve which ones are current."""
    names = [source["file"] for source in case["sources"]]
    if len(set(names)) != len(names) or any(
        not SOURCE_NAME.fullmatch(name) or name in RESERVED_FILES | {ANNOTATION_FILE}
        for name in names
    ):
        raise ValueError("episode source names must be unique local evidence filenames")
    sources = [
        (source["file"], source["input"].encode("utf-8"), source["facts"])
        for source in case["sources"]
    ]
    _, observations = compile_case(sources)
    by_source = {
        item["source"]: (index, item["field"])
        for index, item in enumerate(observations)
    }
    # These IDs carry no semantics. Source-order checks reject cyclic or
    # backwards metadata without deleting any original chart evidence.
    source_order = {name: index for index, name in enumerate(names)}
    records = []
    for index, item in enumerate(observations):
        start, end = item["span"]
        locator = json.dumps(f"{item['field']}={start}:{end}")
        records.append(
            f"relate reported(obs{index}, {item['field']}, {item['value']}) "
            f"source {json.dumps(item['source'])} locator {locator} trust inferred"
        )
    annotations = case["supersedes"]
    seen = set()
    for index, link in enumerate(annotations):
        prior, replacement = link["prior"], link["replacement"]
        if prior not in by_source or replacement not in by_source:
            raise ValueError("a correction must reference two known observations")
        old, old_field = by_source[prior]
        new, new_field = by_source[replacement]
        earlier = source_order[prior.rsplit("#", 1)[0]]
        later = source_order[replacement.rsplit("#", 1)[0]]
        if earlier >= later or old_field != new_field or (prior, replacement) in seen:
            raise ValueError(
                "a correction must replace an earlier finding of the same field once"
            )
        seen.add((prior, replacement))
        records.append(
            f'relate correction(obs{new}, obs{old}) source "{ANNOTATION_FILE}" '
            f'locator "supersedes={index}" trust inferred'
        )

    temporal_rules = (ROOT / "rules/temporal.adj").read_text(encoding="utf-8")
    rules = (ROOT / "rules/er.adj").read_text(encoding="utf-8")
    queries = (ROOT / "rules/queries.adj").read_text(encoding="utf-8")
    program = "\n".join(
        (rules, temporal_rules, *records, queries, "? superseded($S)\n")
    )
    return program, [(name, raw) for name, raw, _ in sources], observations


def execute_episode(case, directory, interpreter):
    program, originals, observations = compile_episode(case)
    directory.mkdir(parents=True, exist_ok=True)
    for name, raw in originals:
        (directory / name).write_bytes(raw)
    (directory / ANNOTATION_FILE).write_text(
        json.dumps({"supersedes": case["supersedes"]}, indent=2) + "\n",
        encoding="utf-8",
    )
    program_file = directory / "case.adj"
    program_file.write_bytes(program.encode("utf-8"))
    native = replay(program_file, interpreter)
    *decision_queries, corrections = native["recall"]
    if corrections["query"] != "superseded(S)":
        raise ValueError("ADJ returned an unexpected correction query")
    replaced = sorted(
        {
            observations[int(answer["bindings"]["S"].removeprefix("obs"))]["source"]
            for answer in corrections["answers"]
        }
    )
    return {
        "id": case["id"],
        "model_calls": 0,
        "results": summarize({"recall": decision_queries}),
        "superseded": replaced,
        "program": str(program_file),
        "source_sha256": {name: sha256(raw).hexdigest() for name, raw in originals},
        "proof": native["recall"],
    }


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--adj-cli", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--cases", type=Path, required=True)
    parser.add_argument("--expected-sha256", help="Verify the frozen case-file bytes")
    args = parser.parse_args()
    data = args.cases.read_bytes()
    if args.expected_sha256 and sha256(data).hexdigest() != args.expected_sha256:
        raise ValueError("temporal cases differ from their frozen SHA-256")
    cases = json.loads(data)
    ids = [case["id"] for case in cases]
    if len(set(ids)) != len(ids) or any(
        not SOURCE_NAME.fullmatch(case_id) for case_id in ids
    ):
        raise ValueError("episode IDs must be unique local names")
    runs = []
    for case in cases:
        directory = args.output / case["id"]
        before_case = {**case, "sources": case["sources"][:1], "supersedes": []}
        before = execute_episode(before_case, directory / "before", args.adj_cli)
        after = execute_episode(case, directory / "after", args.adj_cli)
        runs.append({"id": case["id"], "before": before, "after": after})
    print(json.dumps(runs, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
