"""Render the result JSON files as the markdown tables used in FINDINGS.md (numbers are
generated, never typed).

    python summarize.py RESULTS_DIR META.json > tables.md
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


if __name__ == "__main__":
    main()
