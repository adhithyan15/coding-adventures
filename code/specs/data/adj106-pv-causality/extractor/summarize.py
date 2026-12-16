"""Render the result JSON files as the markdown tables used in FINDINGS.md (numbers are
generated, never typed).

    python summarize.py RESULTS_DIR META.json > tables.md

With ``RESULTS_DIR/v1_scored.json`` (``evaluate.py score`` on v1's records, README 10.6) the first table is the
v1-versus-v2 comparison on the same test documents and the same layered gold.
"""

import json
import sys


def f(x, nd=3):
    return "-" if x is None else (f"{x:.{nd}f}" if isinstance(x, float) else str(x))


def main():
    d, metap = sys.argv[1], sys.argv[2]
    T = json.load(open(f"{d}/test.json"))
    meta = json.load(open(metap))
    sel = json.load(open(f"{d}/select.json"))
    out = []
    A = out.append
    try:
        V1 = json.load(open(f"{d}/v1_scored.json"))
        A(comparison(V1, T))
    except FileNotFoundError:
        pass
    A("### Model and cost\n")
    A(f"* parameters: {T['param_count']:,}; arch {meta['arch']}; steps {meta['steps']}; weights `{T['weights_sha256'][:16]}..`")
    A(f"* training wall time: {meta['train_seconds'] / 60:.0f} min (shared box, one pinned core)")
    A(f"* peak RSS of the evaluation process: {T['peak_rss_mb']:.0f} MB")
    A("* inference (cold cache, model + decode + gate + rulebook, one core): " + "; ".join(
        f"{t}: {v['ms_per_doc']:.0f} ms/doc ({v['mean_bytes']:.0f} B, {v['ms_per_kb']:.0f} ms/KB)" for t, v in T["timing"].items()))
    A(f"* selected checkpoint: step {sel['selected']['step']}, thresholds {sel['selected']['thresholds']}\n")
    A("### Checkpoint selection (validation)\n")
    A("| step | item F1 template | item F1 real | other F1 PHEE | score |\n|---|---|---|---|---|")
    for r in sel["rows"]:
        A(f"| {r['step']} | {f(r['val_item_f1_template'])} | {f(r['val_item_f1_real'])} | {f(r['val_other_f1_phee'])} | {f(r['val_score'])} |")
    A("\n### Span P / R / F1 per predicate variant, test splits (overlap | exact F1)\n")
    for tier, v in T["tiers"].items():
        A(f"**{tier}** ({v['n_docs']} docs, scope: {v['scope']}); micro overlap P/R/F1 = {f(v['micro_overlap']['precision'])}/"
          f"{f(v['micro_overlap']['recall'])}/{f(v['micro_overlap']['f1'])}; micro exact F1 = {f(v['micro_exact']['f1'])}\n")
        A("| class | tp | fp | fn | P | R | F1 overlap | F1 exact |\n|---|---|---|---|---|---|---|---|")
        for k, s in v["span_overlap"].items():
            e = v["span_exact"].get(k, {})
            A(f"| {k} | {s['tp']} | {s['fp']} | {s['fn']} | {f(s['precision'])} | {f(s['recall'])} | {f(s['f1'])} | {f(e.get('f1'))} |")
        A("")
    A("### Naranjo item accuracy (test)\n")
    A("| tier | accuracy (dk = not reported) | recall on gold yes/no | precision of reported | correct | wrong | missed | spurious |\n|---|---|---|---|---|---|---|---|")
    for tier, v in T["tiers"].items():
        if "item_answers" in v:
            t = v["item_answers"]["total"]
            A(f"| {tier} | {f(t['accuracy'])} | {f(t['recall_on_reported'])} | {f(t['precision_of_reported'])} | {t['correct']} | {t['wrong']} | {t['missed']} | {t['spurious']} |")
    A("\n### Category right / wrong / abstain (test)\n")
    A("| tier | n | gold answerable | right | wrong | abstain | selective acc. | coverage | gold abstain: correct abstain / false answer |\n|---|---|---|---|---|---|---|---|---|")
    for tier, v in T["tiers"].items():
        if "category" in v:
            c = v["category"]
            A(f"| {tier} | {c['n']} | {c['gold_answerable']} | {c['right']} | {c['wrong']} | {c['abstain']} | {f(c['selective_accuracy'])} | "
              f"{f(c['coverage_of_answerable'])} | {c['correct_abstain']} / {c['false_answer']} |")
    A("\n### Risk-coverage (confidence = weakest admitted item span score)\n")
    for tier, v in T["tiers"].items():
        if "risk_coverage" in v:
            A(f"**{tier}**: " + "; ".join(f"tau {r['tau']}: coverage {r['coverage']:.2f}, risk {f(r['risk'], 2)}" for r in v["risk_coverage"]) + "\n")
    A("### Failure modes (test)\n")
    for tier, v in T["tiers"].items():
        if "failure_modes" in v:
            A(f"**{tier}**: {json.dumps(v['failure_modes'], sort_keys=True)}; abstain reasons {json.dumps(v['abstain_reasons'])}; "
              f"gold abstain reasons {json.dumps(v['gold_abstain_reasons'])}\n")
    A("### Citation validity (extractor candidates, before the gate)\n")
    for tier, v in T["tiers"].items():
        c = v["citation_validity"]
        A(f"* {tier}: {c['valid']}/{c['candidates']} = {f(c['rate'], 4)}; gate rejections: {v['gate_rejected']}")
    A("\n### Replay (inference)\n")
    A(json.dumps(T["replay"]))
    try:
        R = json.load(open(f"{d}/repro_replay.json"))
        A(f"\n### Replay (training: full run vs a separate {R['step']}-step replay run)\n\nweights equal: {R['weights_equal']}; "
          f"batch stream equal: {R['batches_equal']}; code equal: {R['code_equal']}; {R['full_weights'][:16]}.. vs {R['replay_weights'][:16]}..")
    except FileNotFoundError:
        pass
    try:
        R = json.load(open(f"{d}/repro_full.json"))
        A(f"\n### Replay (training, two full runs)\n\nbit identical: {R['bit_identical']}; checkpoints equal: "
          f"{sum(R['checkpoints'].values())}/{len(R['checkpoints'])}; final {R['final_a'][:16]}.. vs {R['final_b'][:16]}..")
        S = json.load(open(f"{d}/repro_short.json"))
        A(f"\nShort runs ({S['steps']} steps): deterministic flags identical {S['bit_identical_det']}; default flags identical "
          f"{S['bit_identical_default']}; det == default {S['det_equals_default']}")
    except FileNotFoundError:
        pass
    try:
        N = json.load(open(f"{d}/negative_controls.json"))
        A(f"\n### Negative controls\n\nall as expected: {N['all_ok']}; {len(N['controls'])} controls; baseline {N['baseline']['verdict']}\n")
        A("| control | verdict | failing checks |\n|---|---|---|")
        for k, c in N["controls"].items():
            A(f"| {k} | {c['verdict']} | {', '.join(c['failing']) or '-'} |")
        A(f"\nlying producer: {json.dumps(N['lying_producer'])}")
    except FileNotFoundError:
        pass
    try:
        Cx = json.load(open(f"{d}/corrections.json"))
        A(f"\n### Correction locality (pool {Cx['pool_size']}: {Cx['tiers']})\n")
        A("| doc | predicate | before | case override: radius / changed / exact / fixed | phrase rule: radius / changed / exact / fixed / others fixed / broken | fine-tune: fixed / other outputs moved / cat right->wrong / cat wrong->right / same-phrase docs fixed |\n|---|---|---|---|---|---|")
        for r in Cx["cases"]:
            o, p, ft = r["override_case"], r["override_phrase"], r["finetune"]
            A(f"| {r['doc']} | {r['predicate']} | {r['before']} | {o['predicted_radius']} / {o['records_changed']} / {o['predicted_exactly']} / {o['fixed']} | "
              f"{p['predicted_radius']} / {p['records_changed']} / {p['predicted_exactly']} / {p['fixed']} / {p['other_facts_fixed']} / {p['other_facts_broken']} | "
              f"{ft['fixed']} / {ft['other_outputs_moved']} / {ft['other_category_right_to_wrong']} / {ft['other_category_wrong_to_right']} / {ft['same_phrase_fixed']}/{ft['same_phrase_docs']} |")
    except FileNotFoundError:
        pass
    print("\n".join(out))


def _g(v, *path):
    for k in path:
        if v is None:
            return None
        v = v.get(k)
    return v


def comparison(V1: dict, T: dict) -> str:
    """v1 (re-run on the final tier's test documents) vs v2, both scored by the same evaluate.score_tier."""
    rows = [
        ("template", "item span F1 (overlap)", ("item_micro_overlap", "f1")),
        ("template", "item span recall / precision", None),
        ("template", "all-class micro F1 overlap / exact", None),
        ("template", "drug_mention=suspect F1 overlap", ("span_overlap", "drug_mention=suspect", "f1")),
        ("template", "ae_mention F1 overlap", ("span_overlap", "ae_mention", "f1")),
        ("template", "drug_ae_link=present F1 overlap", ("span_overlap", "drug_ae_link=present", "f1")),
        ("template", "Naranjo item accuracy", ("item_answers", "total", "accuracy")),
        ("template", "category right / wrong / abstain", None),
        ("template", "coverage of answerable / selective accuracy", None),
        ("template", "gold-abstain: correct abstain / false answer", None),
        ("template", "abstain `no_subject` (all docs)", ("abstain_reasons", "no_subject")),
        ("template", "abstain `key_fact_not_reported` / `contradiction`", None),
        ("real_naranjo", "item span F1 (overlap)", ("item_micro_overlap", "f1")),
        ("real_naranjo", "category right / wrong / abstain", None),
        ("real_naranjo", "coverage of answerable / selective accuracy", None),
        ("real_narrative_only", "category right / wrong / abstain", None),
        ("phee", "ae_mention F1 overlap (bar 0.6)", ("predicate_overlap", "ae_mention", "f1")),
        ("phee", "drug_mention F1 overlap, value-agnostic (bar 0.6)", ("predicate_overlap", "drug_mention", "f1")),
        ("phee", "drug_mention=suspect F1 overlap", ("span_overlap", "drug_mention=suspect", "f1")),
        ("phee", "non-item micro F1 overlap / exact", None),
    ]

    def cell(res, tier, label, path):
        v = res["tiers"].get(tier)
        if v is None:
            return "-"
        if path is not None:
            return f(_g(v, *path))
        c = v.get("category", {})
        if label.startswith("category"):
            return f"{c['right']} / {c['wrong']} / {c['abstain']}"
        if label.startswith("coverage"):
            return f"{f(c['coverage_of_answerable'])} / {f(c['selective_accuracy'])}"
        if label.startswith("gold-abstain"):
            return f"{c['correct_abstain']} / {c['false_answer']}"
        if label.startswith("abstain `key"):
            return f"{v['abstain_reasons']['key_fact_not_reported']} / {v['abstain_reasons']['contradiction']}"
        if label.startswith("item span recall"):
            return f"{f(v['item_micro_overlap']['recall'])} / {f(v['item_micro_overlap']['precision'])}"
        return f"{f(v['micro_overlap']['f1'])} / {f(v['micro_exact']['f1'])}"
    n = {t: v["n_docs"] for t, v in T["tiers"].items()}
    out = ["### v1 versus v2 (test, final template tier, same documents, same layered gold)\n",
           f"Documents: template {n.get('template')}, real {n.get('real_naranjo')}, PHEE {n.get('phee')}. "
           "v1 = the committed v1 weights (one label layer, trained on the earlier template tier) re-run by v1's own code "
           "with v1's validation-selected thresholds; v2 = the selected v2 checkpoint.\n",
           "| tier | metric | v1 | v2 |", "|---|---|---|---|"]
    for tier, label, path in rows:
        out.append(f"| {tier} | {label} | {cell(V1, tier, label, path)} | {cell(T, tier, label, path)} |")
    return "\n".join(out) + "\n"


if __name__ == "__main__":
    main()
