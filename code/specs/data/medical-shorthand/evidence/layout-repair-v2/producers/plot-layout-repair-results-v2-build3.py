"""Plot measured development coverage and final controlled holdout comparisons.

No model runs here. All plotted values come from the completed audited report.
The complete CSVs retain all fresh-test strata and exact endpoint denominators.
Figures show one seeded synthetic experiment, not clinical accuracy or a
frontier comparison. The training environment is never imported or modified.
"""

import csv
import hashlib
import io
import argparse
import json
from pathlib import Path
from worker_completion_v2 import wait_dependencies, check_code as check_waiter_code

from matplotlib.backends.backend_agg import FigureCanvasAgg
from matplotlib.figure import Figure

WORK = Path("/workspace/medical-extractor-design")
EVIDENCE = Path("/workspace/coding-adventures/code/specs/data/medical-shorthand/evidence/layout-repair-v2")
ROOT = WORK / "layout-repair-figures-v2-build3"
SELF = Path(__file__).read_bytes()
EXPECTED_COLLECTOR = "622f926c716db0e4bae5b69ba9ab367bf156a662b753c5b357a4e685678184af"


def raw(path):
    if path.is_symlink() or any(p.is_symlink() for p in path.parents) or not path.is_file():
        raise RuntimeError("plot input is not an owned regular file")
    with path.open("rb") as stream:
        data = stream.read(32 * 1024 * 1024 + 1)
    if len(data) > 32 * 1024 * 1024:
        raise RuntimeError("plot input budget exceeded")
    return data


APPROVED_LAUNCHERS = {'79e2622c8cb5e13df0cd2bb47a1767211af2312a3f0fd5352be394a87f49f934', 'b21a343a8e50bf130cf570f927624e5347a3a4eaa161db081916e31cf6c2d7c9'}
WAITER_SHA = '76460552ee335de8c9d93c3c562123566116e75fc22c352c3dbdbc1877a8f575'
if check_waiter_code() != WAITER_SHA:
    raise RuntimeError("completion adapter differs from reviewed source")
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--after-receipt", type=Path, action="append", required=True)
arguments = parser.parse_args()
COMPLETION = wait_dependencies(WORK, arguments.after_receipt, {'collector'}, APPROVED_LAUNCHERS)
report_raw = raw(EVIDENCE / "training/report.json")
report = json.loads(report_raw)
if report["stage"] != "complete" or report["clinical_validation"] is not False:
    raise RuntimeError("plotting requires the completed unconfirmed experiment")
collection_raw = raw(EVIDENCE / "COLLECTION.json")
collection = json.loads(collection_raw)
if (collection["producer_sha256"] != EXPECTED_COLLECTOR
        or hashlib.sha256(report_raw).hexdigest() != collection["files"]["training/report.json"]["sha256"]):
    raise RuntimeError("plot source differs from collected audited report")
ROOT.mkdir(mode=0o700)


def csv_bytes(records):
    stream = io.StringIO(newline="")
    writer = csv.DictWriter(stream, fieldnames=list(records[0]))
    writer.writeheader()
    writer.writerows(records)
    return stream.getvalue().encode()


checkpoints = sorted(report["checkpoints"], key=lambda r: r["step"])
development = [{"step": c["step"], "draws": c["exposure"]["draws"],
                "original_unique": c["exposure"]["original_unique"], "target_unique": c["exposure"]["target_unique"],
                "eligible": c["exposure"]["eligible"], "raw_joint_f1": c["dev"]["f1"],
                "raw_exact_note_accuracy": c["dev"]["exact_record_accuracy"], "threshold": c["dev"]["threshold"],
                "selected": c["manifest_sha256"] == report["evaluated_reader"]["manifest_sha256"]}
               for c in checkpoints]
if sum(c["selected"] for c in development) != 1:
    raise RuntimeError("figure selection does not match actual evaluated model")
fresh = []
for model in ("parent", "new"):
    comparison = report["comparisons"]["fresh_test:" + model]
    for stratum, result in [("all", comparison), *sorted(comparison["strata"].items())]:
        for endpoint in ("raw", "grounded"):
            metric = result[endpoint]
            fresh.append({"model": model, "stratum": stratum, "endpoint": endpoint,
                          **{k: metric[k] for k in ("records", "gold", "predicted", "correct", "exact", "precision", "recall", "f1", "exact_record_accuracy")}})
with (ROOT / "development.csv").open("xb") as stream:
    stream.write(csv_bytes(development))
with (ROOT / "fresh-holdout.csv").open("xb") as stream:
    stream.write(csv_bytes(fresh))

figure = Figure(figsize=(9, 7.6), facecolor="white")
FigureCanvasAgg(figure)
grid = figure.add_gridspec(2, 2, height_ratios=(1.05, 1), hspace=.48, wspace=.32,
                         left=.09, right=.98, top=.88, bottom=.13)
axis = figure.add_subplot(grid[0, :])
steps = [c["step"] / 1000 for c in development]
values = [c["raw_joint_f1"] for c in development]
coverage = report["run_config"]["plan"]["coverage_step"] / 1000
axis.axvspan(coverage, report["last_step"] / 1000, color="#dbeafe", alpha=.7,
             label="Eligible after complete coverage")
axis.plot(steps, values, color="#334155", marker="o", linewidth=1.6, markersize=4,
          label="Development raw joint F1")
selected = next(c for c in development if c["selected"])
axis.scatter([selected["step"] / 1000], [selected["raw_joint_f1"]], s=105, marker="*",
             color="#1d4ed8", zorder=5, label="Selected reader")
axis.axvline(coverage, color="#1d4ed8", linestyle="--", linewidth=1)
axis.set(xlim=(0, report["last_step"] / 1000 + .5), ylim=(0, 1), ylabel="Strict joint F1",
         xlabel="CPU updates (thousands; batch 32)", title="Development monitoring and coverage eligibility")
axis.grid(axis="y", alpha=.2)
axis.legend(loc="lower left", frameon=False, fontsize=8)

for index, (metric, title) in enumerate((("f1", "Strict joint F1"), ("exact_record_accuracy", "Exact-note accuracy"))):
    axis = figure.add_subplot(grid[1, index])
    for model, offset, color, label in (("parent", -.18, "#94a3b8", "Parent"), ("new", .18, "#2563eb", "Layout repair v2")):
        values = [report["comparisons"]["fresh_test:" + model][endpoint][metric] for endpoint in ("raw", "grounded")]
        bars = axis.bar([offset, 1 + offset], values, width=.34, color=color, label=label)
        axis.bar_label(bars, labels=[f"{v:.1%}" for v in values], padding=3, fontsize=8)
    axis.set(ylim=(0, 1.08), title=title, ylabel="Score")
    axis.set_xticks([0, 1], ["Raw reader", "CPU grounded"])
    axis.grid(axis="y", alpha=.2)
    axis.set_axisbelow(True)
    if index == 0:
        figure.legend(*axis.get_legend_handles_labels(), loc="center", bbox_to_anchor=(.5, .083), ncol=2, frameon=False, fontsize=8)
figure.suptitle("Metadata layout repair: 200,000 new + 100,000 retained targets", fontsize=13, y=.965)
figure.text(.09, .915, "Final holdout: 4,096 controlled synthetic notes; all original + targeted training notes covered.", fontsize=9)
figure.text(.09, .052, "Unreviewed intended labels; shared language components; 58 concepts / 128-byte events.\n"
            "Not clinical accuracy or a frontier comparison. Exposed layout regressions are reported separately.", fontsize=8, color="#475569")
figure.savefig(ROOT / "results.png", dpi=180, metadata={"Software": "ADJ measured-results producer " + hashlib.sha256(SELF).hexdigest()})
figure.savefig(ROOT / "results.svg", metadata={"Date": None, "Creator": "ADJ measured-results producer " + hashlib.sha256(SELF).hexdigest()})
if (check_waiter_code() != WAITER_SHA or Path(__file__).read_bytes() != SELF or raw(EVIDENCE / "training/report.json") != report_raw
        or raw(EVIDENCE / "COLLECTION.json") != collection_raw):
    raise RuntimeError("plot producer or source report changed")
record = {"producer_sha256": hashlib.sha256(SELF).hexdigest(), "training_report_sha256": hashlib.sha256(report_raw).hexdigest(),
          "model_calls": 0, "clinical_validation": False, "producer_completion": COMPLETION,
          "artifacts": {n: {"bytes": (ROOT / n).stat().st_size, "sha256": hashlib.sha256((ROOT / n).read_bytes()).hexdigest()}
                        for n in ("development.csv", "fresh-holdout.csv", "results.png", "results.svg")}}
with (ROOT / "report.json").open("x") as stream:
    json.dump(record, stream, sort_keys=True, indent=2)
print(json.dumps(record), flush=True)
