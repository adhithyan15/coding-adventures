"""Compile cited ER findings into ADJ and replay the official interpreter."""

import json
import re
from argparse import ArgumentParser
from hashlib import sha256
from pathlib import Path

from .native import replay
from .schema import VALUES

ROOT = Path(__file__).resolve().parent
QUERIES = ("hypothesis", "uncertainty", "follow_up")
BINDINGS = ("H", "U", "F")
SOURCE_NAME = re.compile(r"[a-zA-Z0-9][a-zA-Z0-9._-]*")
RESERVED_FILES = {"case.adj", "evidence.json"}


def validate_local_names(names, reserved=RESERVED_FILES, *, label="source"):
    """Keep the original spelling while protecting case-insensitive filesystems."""
    seen = set()
    for name in names:
        if not isinstance(name, str) or not SOURCE_NAME.fullmatch(name):
            raise ValueError(f"{label} names must be local, non-reserved filenames")
        folded = name.casefold()
        if folded in reserved:
            raise ValueError(f"{label} names must be local, non-reserved filenames")
        if folded in seen:
            raise ValueError(f"{label} names must be unique ignoring case")
        seen.add(folded)


def compile_case(sources, *, reserved=RESERVED_FILES):
    """Compile source-backed findings. Source names become ADJ proof identifiers."""
    sources = tuple(sources)
    validate_local_names((name for name, _, _ in sources), reserved)
    rules = (ROOT / "rules/er.adj").read_text(encoding="utf-8")
    queries = (ROOT / "rules/queries.adj").read_text(encoding="utf-8")
    rows, observations = [], []
    for name, raw, facts in sources:
        for index, fact in enumerate(facts):
            field, value = fact["field"], fact["value"]
            if field not in VALUES or value not in VALUES[field]:
                raise ValueError(f"invalid finding {field}={value}")
            start, end = fact["span"]
            if not 0 <= start < end <= len(raw):
                raise ValueError(f"invalid source span {name} [{start}, {end})")
            quote = raw[start:end].decode("utf-8")
            source_id = f"{name}#f{index}"
            locator = f"{field}={start}:{end}"
            rows.append(
                f"relate finding({field}, {value}) source {json.dumps(source_id)} "
                f"locator {json.dumps(locator)} trust inferred"
            )
            observations.append({**fact, "source": source_id, "quote": quote})
    return "\n".join((rules, *rows, queries)), observations


def summarize(native):
    rec = native["recall"]
    if [result["query"] for result in rec] != [
        f"{q}({v})" for q, v in zip(QUERIES, BINDINGS, strict=False)
    ]:
        raise ValueError("ADJ returned unexpected queries or query order")
    return {
        category: sorted({proof["bindings"][binding] for proof in result["answers"]})
        for category, binding, result in zip(QUERIES, BINDINGS, rec, strict=False)
    }


def execute(directory, sources, cli):
    sources = tuple(sources)
    program, observations = compile_case(sources)
    directory.mkdir(parents=True, exist_ok=True)
    manifest = []
    for name, raw, facts in sources:
        (directory / name).write_bytes(raw)
        manifest.append(
            {"file": name, "sha256": sha256(raw).hexdigest(), "facts": facts}
        )
    program_file = directory / "case.adj"
    program_file.write_bytes(program.encode("utf-8"))
    (directory / "evidence.json").write_text(
        json.dumps(manifest, indent=2) + "\n", encoding="utf-8"
    )
    native = replay(program_file, cli)
    return {
        "program_file": str(program_file),
        "sources": {name: sha256(raw).hexdigest() for name, raw, _ in sources},
        "findings": observations,
        "results": summarize(native),
        "proof": native["recall"],
    }


def demo(model_dir, out, cli, limits):
    from .notes import fixtures
    from .pool import Pool

    notes = fixtures()
    batches = []
    for limit in limits:
        pool = Pool(model_dir, limit=limit)
        requests = []
        for index, note in enumerate((*notes, notes[0]), start=1):
            text = note["input"]
            read = pool.read(text)
            destination = out / f"limit-{limit}" / f"{index:02d}-{note['id']}"
            result = execute(
                destination, [("intake.txt", text.encode(), read["facts"])], cli
            )
            requests.append({**read, **result})
        batches.append({"resident_limit": limit, "requests": requests})
    return batches


def counterfactual(out, cli):
    # These typed findings are experimental controls supplied directly to ADJ.
    intake = "🩺 Intake: new confusion".encode()
    cue = b"new confusion"
    intake_finding = {
        "field": "confusion",
        "value": "present",
        "span": [intake.index(cue), len(intake)],
    }
    addendum = b"fingerstick 48 mg/dL (below range)"
    supplemental = {"field": "glucose", "value": "low", "span": [0, len(addendum)]}
    existing = ("intake.txt", intake, [intake_finding])
    before = execute(out / "before", [existing], cli)
    after = execute(
        out / "after", [existing, ("addendum.txt", addendum, [supplemental])], cli
    )
    changes = {}
    for key, earlier in before["results"].items():
        later = after["results"][key]
        changes[key] = {
            "added": sorted(set(later) - set(earlier)),
            "removed": sorted(set(earlier) - set(later)),
        }
    return {"model_calls": 0, "before": before, "after": after, "changes": changes}


def sensitivity(directory, out, cli):
    """Replay alternate explicit resolutions for the original evidence gaps."""
    manifest = json.loads((directory / "evidence.json").read_text(encoding="utf-8"))
    validate_local_names(
        (entry["file"] for entry in manifest),
        RESERVED_FILES | {"assumption.txt"},
        label="original evidence",
    )
    sources = []
    for entry in manifest:
        name = entry["file"]
        raw = (directory / name).read_bytes()
        if sha256(raw).hexdigest() != entry["sha256"]:
            raise ValueError(f"source bytes changed: {name}")
        sources.append((name, raw, entry["facts"]))
    program, _ = compile_case(sources)
    if (directory / "case.adj").read_bytes() != program.encode("utf-8"):
        raise ValueError("saved ADJ case differs from its evidence or current rulebook")
    baseline = summarize(replay(directory / "case.adj", cli))
    suffixes = (label.partition("_")[2] for label in baseline["uncertainty"])
    fields = sorted({field for field in suffixes if field in VALUES})
    trials = []
    for field in fields:
        original = [
            (name, raw, [fact for fact in facts if fact["field"] != field])
            for name, raw, facts in sources
        ]
        for value in VALUES[field]:
            if value == "uncertain":
                continue
            raw = f"Counterfactual assumption: {field}={value}".encode()
            fact = {"field": field, "value": value, "span": [0, len(raw)]}
            result = execute(
                out / f"{field}-{value}",
                [*original, ("assumption.txt", raw, [fact])],
                cli,
            )
            earlier, later = (
                set(baseline["hypothesis"]),
                set(result["results"]["hypothesis"]),
            )
            trials.append(
                {
                    "field": field,
                    "assumed_value": value,
                    "added_hypotheses": sorted(later - earlier),
                    "removed_hypotheses": sorted(earlier - later),
                    "program_file": result["program_file"],
                }
            )
    return {"model_calls": 0, "baseline": baseline, "counterfactual_trials": trials}


def main(argv=None):
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--adj-cli", type=Path, required=True)
    commands = parser.add_subparsers(dest="command", required=True)
    live = commands.add_parser("demo")
    live.add_argument("--model-dir", type=Path, default=Path("run"))
    live.add_argument("--output", type=Path, required=True)
    live.add_argument("--limits", nargs="+", type=int, default=[1, 4])
    predict = commands.add_parser("predict")
    predict.add_argument("text")
    predict.add_argument("--model-dir", type=Path, default=Path("run"))
    predict.add_argument("--output", type=Path, required=True)
    predict.add_argument("--limit", type=int, default=1)
    cold = commands.add_parser("replay")
    cold.add_argument("file", type=Path)
    test = commands.add_parser("counterfactual")
    test.add_argument("--output", type=Path, required=True)
    what_if = commands.add_parser("sensitivity")
    what_if.add_argument("case_dir", type=Path)
    what_if.add_argument("--output", type=Path, required=True)
    args = parser.parse_args(argv)
    if args.command == "replay":
        native = replay(args.file, args.adj_cli)
        report = {
            "model_calls": 0,
            "results": summarize(native),
            "proof": native["recall"],
        }
    elif args.command == "counterfactual":
        report = counterfactual(args.output, args.adj_cli)
    elif args.command == "sensitivity":
        report = sensitivity(args.case_dir, args.output, args.adj_cli)
    elif args.command == "predict":
        from .pool import Pool

        result = Pool(args.model_dir, limit=args.limit).read(args.text)
        report = {
            **result,
            **execute(
                args.output,
                [("intake.txt", args.text.encode(), result["facts"])],
                args.adj_cli,
            ),
        }
    else:
        report = demo(args.model_dir, args.output, args.adj_cli, args.limits)
    print(json.dumps(report, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
