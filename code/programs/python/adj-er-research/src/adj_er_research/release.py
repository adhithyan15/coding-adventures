"""Build and verify local Hugging Face and Zenodo research release candidates.

This packager uses only the Python standard library. It never contacts a host
or publishes an artifact. Archives are date-free and have normalized metadata.
"""

from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import os
import shutil
import tarfile
import tempfile
from pathlib import Path, PurePosixPath

from .schema import GROUPS, VALUES

MODEL_FILES = (
    "router.json",
    "symptom.json",
    "neuro.json",
    "measurement.json",
    "timeline.json",
)
SELECTIVE_FILES = (*MODEL_FILES, "selective.json")
MIT = """MIT License

Copyright (c) ADJ ER research contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the \"Software\"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
"""


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def _safe_relpath(value: str | Path) -> PurePosixPath:
    rel = PurePosixPath(str(value).replace(os.sep, "/"))
    if (
        rel.is_absolute()
        or not rel.parts
        or any(part in ("", ".", "..") for part in rel.parts)
    ):
        raise ValueError(f"unsafe relative path: {value}")
    if ":" in rel.parts[0] or "\\" in str(value):
        raise ValueError(f"unsafe relative path: {value}")
    return rel


def _copy_file(source: Path, destination: Path) -> None:
    if source.is_symlink() or not source.is_file():
        raise ValueError(f"expected a regular file: {source}")
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, destination)


def _copy_tree(source: Path, destination: Path) -> list[str]:
    """Copy source package files without caches, symlinks, or unsafe names."""
    copied = []
    for path in sorted(source.rglob("*")):
        rel = path.relative_to(source)
        if any(
            part in {"__pycache__", ".ruff_cache", ".pytest_cache"}
            for part in rel.parts
        ):
            continue
        if path.is_symlink():
            raise ValueError(f"source package may not contain symlinks: {path}")
        if path.is_dir() or path.suffix not in {".py", ".adj", ".md"}:
            continue
        safe = _safe_relpath(rel.as_posix())
        target = destination.joinpath(*safe.parts)
        _copy_file(path, target)
        copied.append(safe.as_posix())
    if not copied:
        raise ValueError(f"source package is empty: {source}")
    return copied


def _read_jsonl(path: Path) -> list[dict]:
    rows = []
    with path.open(encoding="utf-8") as stream:
        for line_number, line in enumerate(stream, 1):
            if not line.strip():
                continue
            try:
                row = json.loads(line)
            except json.JSONDecodeError as exc:
                raise ValueError(
                    f"invalid JSONL at {path}:{line_number}: {exc}"
                ) from exc
            if not isinstance(row, dict):
                raise ValueError(f"JSONL rows must be objects: {path}:{line_number}")
            rows.append(row)
    return rows


def _validate_notes(path: Path) -> tuple[list[dict], int]:
    rows = _read_jsonl(path)
    seen = set()
    facts = 0
    for row in rows:
        if not isinstance(row.get("id"), str) or not isinstance(row.get("input"), str):
            raise ValueError(f"each note needs string id/input: {path}")
        if row["id"] in seen:
            raise ValueError(f"duplicate note id {row['id']} in {path}")
        seen.add(row["id"])
        raw = row["input"].encode("utf-8")
        for item in row.get("facts", []):
            start, end = item["span"]
            if not (
                isinstance(start, int)
                and isinstance(end, int)
                and 0 <= start < end <= len(raw)
            ):
                raise ValueError(f"invalid UTF-8 byte span in {path} row {row['id']}")
            raw[start:end].decode("utf-8")
            facts += 1
    return rows, facts


# Only approved report branches, schema labels, counts and digests pass through.
_COUNT_KEYS = frozenset(
    """
    added_train all_queries_exact base_train candidate_spans cases changed_hypothesis_sets
    citations_checked citations_outside_gold demo_uncached_interpreter_calls dev_records
    exact_findings exact_programs exact_queries expert_calls extra_findings f1 findings_and_queries_exact
    findings_exact findings_outside_gold fn fp gold label_calibrators learning_rate margin_threshold
    confidence_threshold max_steps_per_head min_steps_per_head missed_findings model_calls
    native_replays native_semantic_inputs notes notes_with_extra_hypotheses
    notes_with_findings_outside_gold notes_with_missed_hypotheses precision predictions recall
    sampling seed specificity test_used_for_selection tp unique_inputs unique_interpreter_calls
    expert_activations parameters wall_seconds calls_per_note calls required represented
    training_gold windows distinct params positives seconds finding_emissions
    citation_spans_utf8_decodable citation_spans_with_valid_bounds max_resident_expert_pages
    notes_with_findings cue_stratum_quota total_data_rows rows_with_nonempty_narratives
    median_ms p95_ms
    vm_optimizer_steps
""".split()
)
_HASH_KEYS = frozenset(
    """
    case_sha256 corpus_sha256 dev.jsonl er.adj freeze_sha interpreter_sha256 measurement.json
    neuro.json overlay_sha256 primary_selection_freeze queries.adj revision router.json
    sha256 source_sha256 train_prose_sha256 symptom.json test.jsonl test_sha256 timeline.json
""".split()
)
_METRIC_GROUPS = frozenset(
    """
    acs_classic acs_partial always_all ambiguous_chest ambiguous_sweating attribution attribution_mixed
    baseline baseline_audit by_family by_finding_label candidate cardiac_negative contradiction
    curriculum curriculum_audit curriculum_challenge curriculum_original_router_reused_audit
    curriculum_test demo_proof_totals dev distractor_only exact_span_f follow_up glucose_autonomic
    glucose_mixed glucose_neuroglycopenic hypotheses hypothesis inputs_sha256 learned
    mixed mixed_tracks module_sha256 multisignal_ambiguous negation negation_uncertainty
    no_evidence_control novel_wording policies possible_acs possible_hypoglycemia possible_stroke
    prior_selective_audit prior_selective_test pure_noise_control query_sets_exact results
    routing_recall rules_sha256 selected_policy selective splits stroke_focal stroke_language
    router_fit router_dev ordinary ordinary_check long long_check hybrid compact split micro
    span_fit span_dev cue_guard original_router prose_audit reused_test external_neiss source
    literal_cue_proxy random_ood models selection cohorts sampling hybrid_regular compact_regular
    hybrid_prose cpu_timing fit refit_dev guard_dev guard_disjoint_dev target by_target
    stroke_mimic_uncertain systems temporal test train uncertainty vm
""".split()
).union(
    GROUPS, (f"{field}:{value}" for field, values in VALUES.items() for value in values)
)


def _aggregate(value, group=None):
    """Project documented aggregate keys and digest fields without raw payloads."""
    if not isinstance(value, dict):
        raise ValueError("study result must be an aggregate JSON object")
    clean = {}
    for key, child in value.items():
        if key in _METRIC_GROUPS and isinstance(child, dict):
            clean[key] = _aggregate(child, key)
        elif (
            group == "routing_recall"
            and key in GROUPS
            and isinstance(child, list)
            and len(child) == 2
            and all(type(count) is int for count in child)
            and 0 <= child[0] <= child[1]
        ):
            clean[key] = child
        elif (key in _COUNT_KEYS or key in _METRIC_GROUPS) and (
            type(child) in (int, float, bool) or child is None
        ):
            clean[key] = child
        elif (
            key in _HASH_KEYS
            and isinstance(child, str)
            and len(child) in (40, 64)
            and all(c in "0123456789abcdef" for c in child)
        ):
            clean[key] = child
    return clean


def _load_study_result(path: Path) -> object:
    return json.loads(path.read_text(encoding="utf-8"))


def _write_json(path: Path, value) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(value, sort_keys=True, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )


def _hash_manifest(root: Path, *, exclude=()) -> list[dict]:
    excluded = set(exclude)
    records = []
    for path in sorted(root.rglob("*")):
        if not path.is_file():
            continue
        rel = path.relative_to(root).as_posix()
        _safe_relpath(rel)
        if rel in excluded:
            continue
        records.append(
            {"path": rel, "size": path.stat().st_size, "sha256": sha256(path)}
        )
    return records


def _verify_manifest(root: Path, records: list[dict]) -> None:
    for record in records:
        path = root.joinpath(*_safe_relpath(record["path"]).parts)
        if (
            not path.is_file()
            or path.stat().st_size != record["size"]
            or sha256(path) != record["sha256"]
        ):
            raise ValueError(f"release digest mismatch: {record['path']}")


def _tar_gz_deterministic(source: Path, archive: Path) -> None:
    archive.parent.mkdir(parents=True, exist_ok=True)
    with (
        archive.open("wb") as raw,
        gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0) as gz,
    ):
        with tarfile.open(fileobj=gz, mode="w", format=tarfile.PAX_FORMAT) as tar:
            for path in sorted(source.rglob("*")):
                if not path.is_file():
                    continue
                rel = path.relative_to(source).as_posix()
                safe = _safe_relpath(rel)
                info = tarfile.TarInfo("adj-er-research/" + safe.as_posix())
                info.size = path.stat().st_size
                info.mode = 0o644
                info.mtime = 0
                info.uid = info.gid = 0
                info.uname = info.gname = ""
                with path.open("rb") as stream:
                    tar.addfile(info, stream)


def _verify_archive(archive: Path, expected_root: Path) -> None:
    with tempfile.TemporaryDirectory(prefix="adj-er-release-verify-") as temp:
        destination = Path(temp)
        with tarfile.open(archive, "r:gz") as tar:
            for member in tar.getmembers():
                safe = _safe_relpath(member.name)
                if member.issym() or member.islnk() or not member.isfile():
                    raise ValueError(f"unexpected tar member type: {member.name}")
                output = destination.joinpath(*safe.parts)
                output.parent.mkdir(parents=True, exist_ok=True)
                source = tar.extractfile(member)
                if source is None:
                    raise ValueError(f"missing archive member payload: {member.name}")
                output.write_bytes(source.read())
        extracted = destination / "adj-er-research"
        expected = _hash_manifest(expected_root)
        actual = _hash_manifest(extracted)
        if expected != actual:
            raise ValueError(
                "reproducibility archive round-trip differs from staged package"
            )


def _model_card(train_count: int, prose: bool, aggregate: dict) -> str:
    features = (
        "The compact path uses the NN58 Neural VM heads plus a learned symptom overlay. "
        "The prose path uses a sentence-aware multilabel router and four independent CPU-trained "
        "span readers. All extra expert weights page in with their respective readers."
        if prose
        else "The five JSON pages contain a router and four independent NN58 readers."
    )
    comparison = aggregate["files"].get("prose-results", {})
    audit = comparison.get("prose_audit", {}).get("hybrid", {})
    learned = audit.get("policies", {}).get("learned", {})
    always_all = audit.get("policies", {}).get("always_all", {})
    audit_summary = ""
    if audit.get("notes") and all(
        "all_queries_exact" in policy and "expert_calls" in policy
        for policy in (learned, always_all)
    ):
        audit_summary = (
            f"On a frozen {audit['notes']}-note synthetic prose audit, learned routing achieved "
            f"{learned['all_queries_exact']} exact ADJ outputs with {learned['expert_calls']} expert calls. "
            f"Running every expert achieved {always_all['all_queries_exact']} exact outputs with "
            f"{always_all['expert_calls']} calls. Exact output means agreement with the same ADJ rules "
            "run on the synthetic gold findings."
        )
    return f"""---
license: mit
library_name: custom
tags:
  - synthetic-data
  - information-extraction
  - research
---

# ADJ ER research model

This snapshot packages the model selected from a run with {train_count:,} synthetic training notes. {features}
`selective.json` records DEV-calibrated confidence and winner-margin thresholds.
The CPU interpreter derives hypotheses and evidence requests from the cited findings.

## Offline run

Use Python 3.12 or newer and the pinned official ADJ interpreter documented
from the [pinned Rust source](https://github.com/adhithyan15/coding-adventures/tree/153ddb14f32e057d6f71bb45a67d33c54ace94c4/code/packages/rust/adj-lang-cli).
Run from this folder.

```sh
python -B offline_replay.py --model-dir . --input examples.jsonl \\
  --output report.jsonl --adj-cli "$ADJ_LANG_CLI" --evidence-dir evidence
```

Each JSONL response contains the original input, chosen expert routes,
observed page events, and findings. Every finding has a field, a value,
and a half-open UTF-8 byte range into the original input. The optional
native stage writes `case.adj`, the original bytes, and `evidence.json`,
then returns hypotheses, uncertainty, follow-up labels, and proofs that
refer back to those source ranges.
The release was exercised on Apple M2 Max macOS arm64 with CPython 3.12.13.
Python standard-library inference is independent of the training environment.
The Neural VM dependencies and optional NumPy 2.2.6 trainer can reproduce the
hybrid pages with `python -m adj_er_research.reproduce --output run/rebuilt` when
the source package is on PYTHONPATH and the pinned VM dependencies are available.
To rerun a saved program, use
`PYTHONPATH=source python -m adj_er_research.adj --adj-cli "$ADJ_LANG_CLI" replay /path/to/case.adj`.

## Evaluation

{audit_summary}

See `results.json` for aggregate study comparisons and `model-provenance.json`
for the digests of the selected pages.

This is a synthetic agreement benchmark for the readers and a fixed research rulebook.
Its labels and evidence requests have no clinical validation.
"""


def _dataset_card(
    counts: dict, challenge_facts: int, augmented_count=None, audit_count=None
) -> str:
    variants = [("original", "train.jsonl")]
    if augmented_count is not None:
        variants.append(("curriculum", "train-augmented.jsonl"))
    configs = []
    for name, train in variants:
        splits = {
            "train": train,
            "validation": "validation.jsonl",
            "test": "test.jsonl",
            "challenge": "challenge.jsonl",
        }
        if audit_count is not None:
            splits["audit"] = "audit.jsonl"
        configs.extend((f"  - config_name: {name}", "    data_files:"))
        for split, file in splits.items():
            configs.extend((f"      - split: {split}", f"        path: {file}"))
    config_yaml = "\n".join(configs)
    augmented_row = (
        f"| `train-augmented.jsonl` | {augmented_count} | Original notes plus DEV-gap curriculum |\n"
        if augmented_count is not None
        else ""
    )
    audit_row = (
        f"| `audit.jsonl` | {audit_count} | Fresh audit frozen before scoring |\n"
        if audit_count is not None
        else ""
    )
    return f"""---
license: mit
task_categories:
  - token-classification
language:
  - en
tags:
  - synthetic-data
  - research
configs:
{config_yaml}
---

# ADJ ER synthetic evidence-span dataset

The study contains synthetic single-encounter notes with half-open UTF-8 byte spans.

| File | Rows | Role |
| --- | ---: | --- |
| `train.jsonl` | {counts["train"]} | Original TRAIN |
| `validation.jsonl` | {counts["validation"]} | DEV calibration and selection |
| `test.jsonl` | {counts["test"]} | Reused pilot TEST |
| `challenge.jsonl` | {counts["challenge"]} | Independent challenge with {challenge_facts} annotated findings |
{augmented_row}{audit_row}

The `original` and optional `curriculum` configurations share the evaluation splits.
Training provenance and frozen challenge/audit manifests record the digests.
Explicit temporal correction fixtures are a separate JSON file.
The synthetic scope includes no patient records.
"""


def _offline_replay_script() -> str:
    return r'''"""Run the bundled reader and optionally the native ADJ interpreter."""
import argparse
import json
import sys
from pathlib import Path


def distinct_replay_paths(paths):
    names, identities = set(), set()
    for path in paths:
        key = str(path.resolve()).casefold()
        if key in names:
            return False
        names.add(key)
        try:
            stat = path.stat()
        except FileNotFoundError:
            continue
        identity = (stat.st_dev, stat.st_ino)
        if stat.st_ino:
            if identity in identities:
                return False
            identities.add(identity)
    return True


def replay_paths(args, lines, evidence_names):
    yield args.input
    yield args.output
    if args.evidence_dir is not None:
        yield args.evidence_dir
        for index, line in enumerate(lines):
            if line.strip():
                directory = args.evidence_dir / f"{index:06d}"
                yield directory
                for name in evidence_names:
                    yield directory / name


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-package", type=Path,
                        default=Path(__file__).resolve().parent / "source" / "adj_er_research")
    parser.add_argument("--model-dir", type=Path, required=True)
    parser.add_argument("--input", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--always-all", action="store_true")
    parser.add_argument("--resident-limit", type=int, default=1)
    parser.add_argument("--adj-cli", type=Path)
    parser.add_argument("--evidence-dir", type=Path)
    args = parser.parse_args()
    if bool(args.adj_cli) != bool(args.evidence_dir):
        parser.error("--adj-cli and --evidence-dir must be provided together")
    sys.path.insert(0, str(args.source_package.resolve().parent))
    from adj_er_research.pool import Pool
    from adj_er_research.adj import RESERVED_FILES, execute

    evidence_names = sorted(RESERVED_FILES | {"intake.txt"})
    with args.input.open(encoding="utf-8") as source:
        lines = source
        if args.evidence_dir is not None and not source.seekable():
            lines = list(source)
        if not distinct_replay_paths(replay_paths(args, lines, evidence_names)):
            parser.error("input, output and generated evidence must be distinct paths")
        if args.evidence_dir is not None and lines is source:
            source.seek(0)
        pool = Pool(args.model_dir, limit=args.resident_limit)
        args.output.parent.mkdir(parents=True, exist_ok=True)
        with args.output.open("w", encoding="utf-8") as dest:
            for index, line in enumerate(lines):
                if not line.strip():
                    continue
                record = json.loads(line)
                read = pool.read(record["input"], always_all=args.always_all)
                result = {"id": record.get("id"), **read}
                if args.adj_cli:
                    directory = args.evidence_dir / f"{index:06d}"
                    result.update(execute(directory, [("intake.txt", read["input"].encode("utf-8"),
                                                      read["facts"])], args.adj_cli))
                dest.write(json.dumps(result, ensure_ascii=False, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
'''


def build_release(
    baseline_run: Path,
    selective_model: Path,
    challenge_folder: Path,
    source_package: Path,
    output_dir: Path,
    study_results=(),
    metadata_path=None,
    curriculum_run=None,
    audit_folder=None,
    examples_path=None,
) -> dict:
    """Stage both HF folders and a deterministic source/data/model archive."""
    baseline_run, selective_model, challenge_folder, source_package = map(
        Path, (baseline_run, selective_model, challenge_folder, source_package)
    )
    output_dir = Path(output_dir).resolve()
    for source in (
        baseline_run,
        selective_model,
        challenge_folder,
        source_package,
        curriculum_run,
        audit_folder,
    ):
        if source is not None and output_dir.is_relative_to(Path(source).resolve()):
            raise ValueError("output directory must be outside every source directory")
    if output_dir.exists() and any(output_dir.iterdir()):
        raise ValueError(f"output directory must be empty: {output_dir}")
    output_dir.mkdir(parents=True, exist_ok=True)
    required_challenge = ("challenge.jsonl", "manifest.json", "temporal.json")
    for name in required_challenge:
        if not (challenge_folder / name).is_file():
            raise FileNotFoundError(challenge_folder / name)
    for name in (
        "train.jsonl",
        "dev.jsonl",
        "test.jsonl",
        "metrics.json",
        *MODEL_FILES,
    ):
        if not (baseline_run / name).is_file():
            raise FileNotFoundError(baseline_run / name)
    for name in SELECTIVE_FILES:
        if not (selective_model / name).is_file():
            raise FileNotFoundError(selective_model / name)
    if not source_package.is_dir():
        raise FileNotFoundError(source_package)
    if source_package.name != "adj_er_research" or source_package.is_symlink():
        raise ValueError("source package must be a regular adj_er_research directory")

    challenge_manifest = json.loads(
        (challenge_folder / "manifest.json").read_text(encoding="utf-8")
    )
    if challenge_manifest.get("sha256") != sha256(challenge_folder / "challenge.jsonl"):
        raise ValueError("challenge.jsonl digest does not match challenge manifest")
    if challenge_manifest.get("temporal_sha256") != sha256(
        challenge_folder / "temporal.json"
    ):
        raise ValueError("temporal.json digest does not match challenge manifest")
    challenge_rows, challenge_facts = _validate_notes(
        challenge_folder / "challenge.jsonl"
    )
    if len(challenge_rows) != challenge_manifest.get("count"):
        raise ValueError("challenge count differs from manifest")
    if challenge_facts != challenge_manifest.get("facts"):
        raise ValueError("challenge fact count differs from manifest")

    split_sources = {
        "train": baseline_run / "train.jsonl",
        "validation": baseline_run / "dev.jsonl",
        "test": baseline_run / "test.jsonl",
        "challenge": challenge_folder / "challenge.jsonl",
    }
    counts = {}
    split_hashes = {}
    for split, path in split_sources.items():
        rows, _ = _validate_notes(path)
        counts[split] = len(rows)
        split_hashes[split] = sha256(path)

    augmented_train, augmented_count = None, None
    if curriculum_run is not None:
        curriculum_run = Path(curriculum_run)
        augmented_train = curriculum_run / "train.jsonl"
        if not augmented_train.is_file():
            raise FileNotFoundError(augmented_train)
        augmented_rows, _ = _validate_notes(augmented_train)
        augmented_count = len(augmented_rows)
        with (
            split_sources["train"].open("rb") as initial,
            augmented_train.open("rb") as full,
        ):
            if any(line != full.readline() for line in initial):
                raise ValueError(
                    "augmented TRAIN must preserve the original rows byte-for-byte"
                )
        for name in MODEL_FILES:
            if sha256(selective_model / name) != sha256(curriculum_run / name):
                raise ValueError(
                    "selected model pages differ from the supplied curriculum run"
                )

    audit_rows, audit_facts = None, None
    if audit_folder is not None:
        audit_folder = Path(audit_folder)
        audit_path, audit_manifest_path = (
            audit_folder / "audit.jsonl",
            audit_folder / "manifest.json",
        )
        if not audit_path.is_file() or not audit_manifest_path.is_file():
            raise FileNotFoundError("audit folder needs audit.jsonl and manifest.json")
        audit_manifest = json.loads(audit_manifest_path.read_text(encoding="utf-8"))
        if audit_manifest.get("sha256") != sha256(audit_path):
            raise ValueError("audit.jsonl digest does not match audit manifest")
        audit_rows, audit_facts = _validate_notes(audit_path)
        if len(audit_rows) != audit_manifest.get("count"):
            raise ValueError("audit row count differs from manifest")
        if sum(len(row.get("facts", [])) for row in audit_rows) != audit_manifest.get(
            "facts"
        ):
            raise ValueError("audit fact count differs from manifest")
        heldout_inputs = {
            row["input"]
            for split in ("validation", "test", "challenge")
            for row in _validate_notes(split_sources[split])[0]
        }
        audit_inputs = [row["input"] for row in audit_rows]
        if len(audit_inputs) != len(set(audit_inputs)) or heldout_inputs.intersection(
            audit_inputs
        ):
            raise ValueError("fresh audit notes overlap audit or held-out note text")
        if augmented_train is not None:

            def phrases(rows):
                for row in rows:
                    raw = row["input"].encode("utf-8")
                    for fact in row.get("facts", []):
                        start, end = fact["span"]
                        yield " ".join(
                            raw[start:end].decode("utf-8").casefold().split()
                        )

            if not set(phrases(audit_rows)).isdisjoint(phrases(augmented_rows)):
                raise ValueError(
                    "fresh audit evidence phrase overlaps augmented training evidence"
                )

    hf_model = output_dir / "huggingface" / "model"
    hf_dataset = output_dir / "huggingface" / "dataset"
    for name in SELECTIVE_FILES:
        _copy_file(selective_model / name, hf_model / name)
    (hf_model / "LICENSE").write_text(MIT, encoding="utf-8")
    _write_json(
        hf_model / "model-provenance.json",
        {
            "pages": {name: sha256(selective_model / name) for name in SELECTIVE_FILES},
            "training_rows": augmented_count or counts["train"],
            "training_sha256": sha256(augmented_train or split_sources["train"]),
        },
    )
    examples = (
        challenge_rows[:4]
        if examples_path is None
        else _validate_notes(Path(examples_path))[0]
    )
    if not examples:
        raise ValueError("the exported example set must contain synthetic notes")
    with (hf_model / "examples.jsonl").open("w", encoding="utf-8") as stream:
        for row in examples:
            stream.write(json.dumps(row, ensure_ascii=False, sort_keys=True) + "\n")
    data_names = {
        "train": "train.jsonl",
        "validation": "validation.jsonl",
        "test": "test.jsonl",
        "challenge": "challenge.jsonl",
    }
    for split, source in split_sources.items():
        _copy_file(source, hf_dataset / data_names[split])
    if augmented_train is not None:
        _copy_file(augmented_train, hf_dataset / "train-augmented.jsonl")
    training_provenance = {
        "original_train": {
            "file": "train.jsonl",
            "rows": counts["train"],
            "sha256": split_hashes["train"],
        }
    }
    if augmented_train is not None:
        training_provenance["augmented_train"] = {
            "file": "train-augmented.jsonl",
            "source_run": Path(curriculum_run).name,
            "rows": augmented_count,
            "sha256": sha256(augmented_train),
            "includes_original_train_unchanged": True,
        }
        if audit_rows is not None:
            training_provenance["augmented_train"][
                "fresh_audit_evidence_phrases_excluded"
            ] = True
    _write_json(hf_dataset / "training-provenance.json", training_provenance)
    if audit_folder is not None:
        _copy_file(audit_folder / "audit.jsonl", hf_dataset / "audit.jsonl")
        _copy_file(audit_folder / "manifest.json", hf_dataset / "audit-manifest.json")
        if (audit_folder / "audit.py").is_file():
            _copy_file(audit_folder / "audit.py", hf_dataset / "audit.py")
    _copy_file(challenge_folder / "temporal.json", hf_dataset / "temporal.json")
    _copy_file(
        challenge_folder / "manifest.json", hf_dataset / "challenge-manifest.json"
    )
    (hf_dataset / "README.md").write_text(
        _dataset_card(
            counts,
            challenge_facts,
            augmented_count,
            len(audit_rows) if audit_rows is not None else None,
        ),
        encoding="utf-8",
    )
    (hf_dataset / "LICENSE").write_text(MIT, encoding="utf-8")
    replay = _offline_replay_script()
    (hf_model / "offline_replay.py").write_text(replay, encoding="utf-8")
    _copy_tree(source_package, hf_model / "source" / source_package.name)

    package = output_dir / "zenodo" / "package"
    package.mkdir(parents=True, exist_ok=True)
    for name in MODEL_FILES:
        _copy_file(baseline_run / name, package / "models" / "baseline" / name)
    for name in SELECTIVE_FILES:
        _copy_file(selective_model / name, package / "models" / "selective" / name)
    for split, source in split_sources.items():
        _copy_file(source, package / "data" / data_names[split])
    if augmented_train is not None:
        _copy_file(augmented_train, package / "data" / "train-augmented.jsonl")
    _write_json(package / "data" / "training-provenance.json", training_provenance)
    if audit_folder is not None:
        _copy_file(audit_folder / "audit.jsonl", package / "data" / "audit.jsonl")
        _copy_file(
            audit_folder / "manifest.json", package / "data" / "audit-manifest.json"
        )
        if (audit_folder / "audit.py").is_file():
            _copy_file(audit_folder / "audit.py", package / "data" / "audit.py")
    _copy_file(challenge_folder / "temporal.json", package / "data" / "temporal.json")
    _copy_file(
        challenge_folder / "manifest.json", package / "data" / "challenge-manifest.json"
    )
    source_listing = _copy_tree(
        source_package, package / "source" / source_package.name
    )
    (package / "offline_replay.py").write_text(replay, encoding="utf-8")
    _copy_file(hf_model / "examples.jsonl", package / "examples.jsonl")

    aggregate = {"files": {}}
    result_paths = [Path(path) for path in study_results]
    if metadata_path is not None:
        result_paths.append(Path(metadata_path))
    for path in result_paths:
        name = path.stem
        clean_name = (
            "".join(ch.lower() if ch.isalnum() else "-" for ch in name).strip("-")
            or "study"
        )
        clean_name = clean_name[:48]
        clean_result = _aggregate(_load_study_result(path))
        if clean_name in aggregate["files"] or clean_name == "curriculum-run":
            raise ValueError(
                f"duplicate or reserved aggregate result name: {clean_name}"
            )
        aggregate["files"][clean_name] = clean_result
    if curriculum_run is not None and (Path(curriculum_run) / "metrics.json").is_file():
        aggregate["files"]["curriculum-run"] = _aggregate(
            _load_study_result(Path(curriculum_run) / "metrics.json")
        )
    _write_json(package / "metrics" / "aggregate-public.json", aggregate)
    _write_json(hf_model / "results.json", aggregate)
    (hf_model / "README.md").write_text(
        _model_card(
            augmented_count or counts["train"],
            "prose_reader"
            in json.loads((selective_model / "selective.json").read_bytes()),
            aggregate,
        ),
        encoding="utf-8",
    )

    (package / "README.md").write_text(
        f"""# ADJ ER synthetic research reproducibility package

The archive is an offline, date-free snapshot. It contains frozen baseline and selected model pages, generated data splits, challenge and temporal fixtures, the exact source package, and aggregate public metrics. No patient records are included.

## Offline reader replay

Run Python 3.12 or newer with the locally installed official ADJ interpreter:

```sh
python -B offline_replay.py --source-package source/{source_package.name} \\
  --model-dir models/selective --input examples.jsonl --output replay.jsonl --adj-cli "$ADJ_LANG_CLI" --evidence-dir evidence
```

See `metrics/aggregate-public.json` for synthetic agreement results. The clinical hypotheses have no clinical validation.

The archive normalizes tar ownership, permissions, and modification times and uses sorted paths. `release-manifest.json` lists SHA-256 and sizes for every other file inside this package; it omits itself to avoid a circular digest.
""",
        encoding="utf-8",
    )
    (package / "LICENSE").write_text(MIT, encoding="utf-8")

    package_manifest = _hash_manifest(package, exclude={"release-manifest.json"})
    _write_json(
        package / "release-manifest.json",
        {
            "format": "adj-er-release-v1",
            "archive_determinism": "sorted paths; mtime=0; uid/gid=0; mode=0644; gzip mtime=0",
            "source_files": source_listing,
            "files": package_manifest,
            "split_sha256": split_hashes,
        },
    )
    _verify_manifest(package, package_manifest)
    archive = output_dir / "zenodo" / "adj-er-research-reproducibility.tar.gz"
    _tar_gz_deterministic(package, archive)
    _verify_archive(archive, package)
    release_manifest = {
        "format": "adj-er-local-release-v1",
        "archive": {
            "path": archive.relative_to(output_dir).as_posix(),
            "size": archive.stat().st_size,
            "sha256": sha256(archive),
        },
        "files": _hash_manifest(output_dir, exclude={"release-manifest.json"}),
    }
    _write_json(output_dir / "release-manifest.json", release_manifest)
    _verify_manifest(output_dir, release_manifest["files"])
    return {
        "output_dir": str(output_dir),
        "counts": counts,
        "challenge_facts": challenge_facts,
        "archive": str(archive),
        "archive_sha256": sha256(archive),
        "package_files": len(package_manifest),
        "source_files": len(source_listing),
        "augmented_train_count": augmented_count,
        "audit_count": len(audit_rows) if audit_rows is not None else None,
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline-run", type=Path, required=True)
    parser.add_argument("--selective-model", type=Path, required=True)
    parser.add_argument("--challenge-folder", type=Path, required=True)
    parser.add_argument(
        "--source-package",
        type=Path,
        required=True,
        help="exact adj_er_research source package directory",
    )
    parser.add_argument("--study-result", type=Path, action="append", default=[])
    parser.add_argument(
        "--metadata", type=Path, help="optional aggregate JSON result/metadata file"
    )
    parser.add_argument(
        "--curriculum-run",
        type=Path,
        help="optional augmented run containing train.jsonl and aggregate metrics.json",
    )
    parser.add_argument(
        "--audit-folder",
        type=Path,
        help="optional local fresh-audit folder with audit.jsonl and manifest.json",
    )
    parser.add_argument(
        "--examples-jsonl", type=Path, help="optional annotated synthetic demo sequence"
    )
    parser.add_argument("--output-dir", type=Path, required=True)
    args = parser.parse_args(argv)
    result = build_release(
        args.baseline_run,
        args.selective_model,
        args.challenge_folder,
        args.source_package,
        args.output_dir,
        args.study_result,
        args.metadata,
        args.curriculum_run,
        args.audit_folder,
        args.examples_jsonl,
    )
    print(json.dumps(result, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
