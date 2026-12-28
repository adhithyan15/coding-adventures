"""Independent offline guest-counter audit; no Callgrind/native process runs."""

import hashlib
import itertools
import json
import re
from collections import defaultdict
from pathlib import Path

ROOT = Path("/workspace/safex-research/cpu-kernel-probe/receipt-instructions-20261228")
OUT = Path(__file__).resolve().parent
sha = lambda p: hashlib.sha256(p.read_bytes()).hexdigest()
m = json.loads((ROOT / "profile-manifest.json").read_text())
b = json.loads((ROOT / "build-manifest.json").read_text())
assert sha(ROOT / "build-manifest.json") == m["build_manifest_sha256"]
assert sha(ROOT / "run.py") == m["runner_sha256"]
assert sha(ROOT / "profile.rs") == b["harness_sha256"]
assert sha(Path(m["tool"])) == m["tool_sha256"]
assert m["source_commit"] == "bdf6f657dd3f8be9e4e6f21702edc8ede6525269"
assert m["baseline"] == "40bd392b4f67fb31944404b062a1cf8d62d88a33"
for v in b["variants"]:
    assert sha(ROOT / v["variant"] / "profile") == v["profile_sha256"]
    assert sha(ROOT / v["variant"] / "libsafex_vm.rlib") == v["rlib_sha256"]
assert len(m["jobs"]) == 68
main = {}
repeat = {}
profiles = []
for job in m["jobs"]:
    path = ROOT / job["path"]
    text = path.read_text()
    assert sha(path) == job["profile_sha256"]
    stdout = path.with_suffix(".stdout.txt")
    assert sha(stdout) == job["stdout_sha256"]
    assert "receipt_profile::profile_calls" in text
    events = next(
        line.split(": ", 1)[1].split()
        for line in text.splitlines()
        if line.startswith("events: ")
    )
    summary = next(
        list(map(int, line.split(": ", 1)[1].split()))
        for line in text.splitlines()
        if line.startswith("summary: ")
    )
    totals = next(
        list(map(int, line.split(": ", 1)[1].split()))
        for line in text.splitlines()
        if line.startswith("totals: ")
    )
    assert summary == totals and len(events) == len(summary)
    metrics = dict(zip(events, summary))
    assert metrics == job["metrics"]
    assert (
        "--collect-atstart=no" in job["command"]
        and "--toggle-collect=*profile_calls*" in job["command"]
    )
    for option in [
        "--I1=32768,8,64",
        "--D1=32768,8,64",
        "--LL=8388608,16,64",
        "--branch-sim=yes",
        "--cache-sim=yes",
    ]:
        assert option in job["command"]
    assert job["command"][-2:] == [job["case"], str(job["rounds"])]
    key = (job["case"], job["rounds"], job["variant"])
    dest = main if job["label"] == "main" else repeat
    assert key not in dest
    dest[key] = (metrics, stdout.read_bytes())
    # Sum exclusive event rows independently, omitting call-arc inclusive rows.
    # The retained format uses exactly two position columns (instruction,line).
    assert "positions: instr line" in text
    own = defaultdict(int)
    names = {}
    current = None
    pending_call = False
    for line in text.splitlines():
        if line.startswith(("fn=", "cfn=")):
            match = re.fullmatch(r"(fn|cfn)=\((\d+)\)(?: (.*))?", line)
            assert match, line
            if match[1] == "fn":
                current = match[2]
            if match[3] is not None:
                names[match[2]] = match[3]
        elif line.startswith("calls="):
            pending_call = True
        elif line and (line[0] in "+-*" or line.startswith("0x") or line[0].isdigit()):
            fields = line.split()
            assert len(fields) >= 2, line
            ir = int(fields[2]) if len(fields) > 2 else 0
            if not pending_call:
                assert current is not None
                own[current] += ir
            pending_call = False
    assert sum(own.values()) == metrics["Ir"], (path, sum(own.values()), metrics["Ir"])
    named = [
        {"fn_id": k, "name": names.get(k, "unknown"), "Ir": v} for k, v in own.items()
    ]
    profiles.append(
        {
            "key": key,
            "profile_sha256": job["profile_sha256"],
            "Ir": metrics["Ir"],
            "exclusive_Ir": named,
        }
    )
cases = {key[0] for key in main}
assert len(cases) == 16
assert set(main) == set(
    itertools.product(cases, [100, 200], ["control", "helper-only"])
)
assert len(repeat) == 4
for key, value in repeat.items():
    assert value == main[key]
slopes = []
for case in sorted(cases):
    row = {"case": case}
    for variant in ["control", "helper-only"]:
        first = main[(case, 100, variant)][0]
        second = main[(case, 200, variant)][0]
        row[variant + "_guest_Ir_per_added_query"] = (second["Ir"] - first["Ir"]) / 100
        row[variant + "_event_slopes"] = {
            event: (second[event] - first[event]) / 100 for event in first
        }
    for n in [100, 200]:
        assert main[(case, n, "control")][1] == main[(case, n, "helper-only")][1]
    row["guest_Ir_delta_per_query"] = (
        row["helper-only_guest_Ir_per_added_query"]
        - row["control_guest_Ir_per_added_query"]
    )
    slopes.append(row)
result = {
    "status": "PASS",
    "source_commit": m["source_commit"],
    "baseline": m["baseline"],
    "profile_manifest_sha256": sha(ROOT / "profile-manifest.json"),
    "build_manifest_sha256": sha(ROOT / "build-manifest.json"),
    "audit_script_sha256": sha(Path(__file__)),
    "profiles": 68,
    "cases": 16,
    "exact_event_and_stdout_repeats": 4,
    "independent_exclusive_Ir_sums_match_all_totals": True,
    "slopes": slopes,
    "per_profile_function_counts": profiles,
    "scope": "Offline independent hashes, raw summary/totals, exclusive instruction accounting, completeness, output equality, repeats and 100→200 slopes. Includes host marker/loop/black_box. Cache and branch events use fixed declared simulator models. No hardware counters, native latency, causal explanation of wall regressions, release approval or safety proof.",
}
(OUT / "instruction-audit.json").write_text(json.dumps(result, indent=2) + "\n")
print(
    json.dumps(
        {
            k: result[k]
            for k in [
                "status",
                "profiles",
                "cases",
                "exact_event_and_stdout_repeats",
                "independent_exclusive_Ir_sums_match_all_totals",
            ]
        }
    )
)
print(
    json.dumps(
        [
            {
                k: v
                for k, v in row.items()
                if k
                in [
                    "case",
                    "control_guest_Ir_per_added_query",
                    "helper-only_guest_Ir_per_added_query",
                    "guest_Ir_delta_per_query",
                ]
            }
            for row in slopes
        ],
        indent=2,
    )
)
