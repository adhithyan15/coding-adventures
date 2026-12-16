"""Print the FINDINGS tables (markdown) from the results JSON files.

    python summarize.py results/
"""
import json
import os
import sys


def load(d, n):
    p = os.path.join(d, n)
    return json.load(open(p)) if os.path.exists(p) else None


def pct(a, n):
    return f"{100 * a / n:.1f}%"


def row3(t):
    n = t["n"]
    return (f"{t['answered_correct']} ({pct(t['answered_correct'], n)}) | "
            f"{t['answered_wrong']} ({pct(t['answered_wrong'], n)}) | "
            f"{t['abstained_ok'] + t['abstained_missed']} "
            f"({pct(t['abstained_ok'] + t['abstained_missed'], n)}; "
            f"{t['abstained_ok']} right, {t['abstained_missed']} missed)")


def main():
    d = sys.argv[1]
    ev = load(d, "eval_s0.json")
    if ev:
        print("### answered-correct / answered-WRONG / abstained, per condition\n")
        print("| condition | n | E correct | E WRONG | E abstained | I correct | I WRONG | I abstained |")
        print("|---|---:|---|---|---|---|---|---|")
        for name, v in ev["splits"].items():
            print(f"| {name} | {v['E']['n']} | {row3(v['E'])} | {row3(v['I'])} |")
        print("\n### Gated I and the in-weights multi-hop model given PERFECT evidence\n")
        print("| condition | I (ungated) WRONG | I gated by the verifier: correct | WRONG | abstained/rejected "
              "| verifier rejections | E2deep (gold evidence) correct | WRONG | abstained |")
        print("|---|---|---|---|---|---:|---|---|---|")
        for name, v in ev["splits"].items():
            g, e2, i0 = v["I_gated"], v["E2deep_gold_evidence"], v["I"]
            n = g["n"]
            print(f"| {name} | {i0['answered_wrong']} ({pct(i0['answered_wrong'], n)}) | "
                  f"{g['answered_correct']} ({pct(g['answered_correct'], n)}) | "
                  f"{g['answered_wrong']} ({pct(g['answered_wrong'], n)}) | "
                  f"{g['abstained_ok'] + g['abstained_missed']} | {v['I_rejected_by_verifier']} | "
                  f"{e2['answered_correct']} ({pct(e2['answered_correct'], n)}) | "
                  f"{e2['answered_wrong']} ({pct(e2['answered_wrong'], n)}) | "
                  f"{e2['abstained_ok'] + e2['abstained_missed']} |")
        print("\n### Arm I: invalid citations vs wrong answers, evidence correctness\n")
        print("| condition | I answered | support FAIL | inadmissible pointer | bytes FAIL | copy FAIL "
              "| chain FAIL | evidence == gold | gold subset of evidence | extra sentences/query |")
        print("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|")
        for name, v in ev["splits"].items():
            i, e = v["I_invalid"], v["I_evidence"]
            print(f"| {name} | {i['answered']} | {i['support']} | {i['pointer']} | {i['bytes']} | "
                  f"{i['copy']} | {i['chain']} | {e['exact_set']:.3f} | {e['gold_subset']:.3f} | "
                  f"{e['mean_extra_sentences']:.2f} |")
        print("\n### Arm E: attention provenance (best head chosen on id_d1)\n")
        print("| condition | answer chars whose argmax attention is the admissible name char "
              "| top-k attended sentences == gold evidence (correct answers only) |")
        print("|---|---|---|")
        for name, v in ev["splits"].items():
            a = v["E_attention"]
            print(f"| {name} | {a['answer_char_ptr_hit']:.3f} (n={a['n_chars']}) | "
                  f"{a['topk_sentences_eq_gold']:.3f} (n={a['n_ex']}) |")
        print("\n### Risk-coverage (mix: " + ", ".join(ev["mix"]) + ")\n")
        for arm, r in ev["risk_coverage"].items():
            print(f"- **{arm}**: n={r['n']}, answerable={r['answerable']}, answered={r['answered']}, "
                  f"answered-wrong={r['answered_wrong']}, coverage at 0 wrong (of all)="
                  f"{r['coverage_at_zero_wrong']:.3f}, of answerable="
                  f"{r['answerable_coverage_at_zero_wrong']:.3f}")
        print("\n| arm | coverage | wrong rate (of all) | selective risk | answerable recall |")
        print("|---|---:|---:|---:|---:|")
        for arm, r in ev["risk_coverage"].items():
            for p in r["curve"][::max(1, len(r["curve"]) // 6)]:
                print(f"| {arm} | {p['coverage']:.3f} | {p['wrong_rate']:.4f} | "
                      f"{p['selective_risk']:.4f} | {p['answerable_recall']:.3f} |")
        print("\n### Cost per answer (CPU, batch 1)\n")
        print("```\n" + json.dumps(ev["cost"], indent=1) + "\n```")
    co = load(d, "corrections_s0.json")
    if co:
        print("\n### Correction locality\n")
        eE = co["E_rows"]
        print(f"E: {len(eE)} fine-tunes; fixed {sum(r['fixed'] for r in eE)}/{len(eE)}; "
              f"others changed per fix mean {sum(r['others_changed'] for r in eE) / max(len(eE), 1):.1f}; "
              f"correct->wrong {sum(r['correct_to_wrong'] for r in eE)}; "
              f"wrong->correct {sum(r['wrong_to_correct'] for r in eE)}; "
              f"paraphrases correct before {sum(r['para_correct_before'] for r in eE)}"
              f"/{sum(r['para_n'] for r in eE)} after {sum(r['para_correct_after'] for r in eE)}")
        print("\n| fix | cond | before -> after (gold) | others changed | c->w | w->c | same doc | other docs | paraphrases ok before/after |")
        print("|---|---|---|---:|---:|---:|---:|---:|---|")
        for r in eE:
            print(f"| {r['idx']} | {r['cond']} | {r['before']} -> {r['after']} ({r['gold']}) | "
                  f"{r['others_changed']} | {r['correct_to_wrong']} | {r['wrong_to_correct']} | "
                  f"{r['changed_same_doc']} | {r['changed_other_docs']} | "
                  f"{r['para_correct_before']}/{r['para_n']} -> {r['para_correct_after']}/{r['para_n']} |")
        for key, title in (("I_selection_override_rows", "I-A selection override"),
                           ("I_premise_override_rows", "I-B premise text override")):
            rows = co[key]
            print(f"\n{title}: {len(rows)} edits; predicted set == changed set in "
                  f"{sum(r['predicted_exactly'] for r in rows)}/{len(rows)}; collateral records "
                  f"{sum(r['collateral_records'] for r in rows)}; other records bit-identical "
                  f"(min over edits) {min((r['others_bit_identical'] for r in rows), default=0)}/{co['pool_size']}")
            print("\n| edit | predicted records | changed records | exact | collateral | answer outputs changed/fixed |")
            print("|---|---:|---:|---|---:|---|")
            for j, r in enumerate(rows):
                extra = (f"fixed={r['fixed']}" if "fixed" in r else f"answers changed={r['answers_changed']}")
                print(f"| {j} | {len(r['predicted'])} | {len(r['records_changed'])} | "
                      f"{r['predicted_exactly']} | {r['collateral_records']} | {extra} |")
    ar = load(d, "arm_r.json")
    if ar:
        print("\n### Arm R (oracle extraction + ADJ rulebook, real CLI)\n")
        print("| split | n | correct | WRONG | abstained (ok/missed) | bad citations | CLI ms/query (wall/cpu) |")
        print("|---|---:|---:|---:|---|---:|---|")
        for k, t in ar["splits_v3"].items():
            print(f"| {k} | {t['n']} | {t['answered_correct']} | {t['answered_wrong']} | "
                  f"{t['abstained_ok']}/{t['abstained_missed']} | {t['bad_citations']} | "
                  f"{t['cli_wall_per_query_ms']:.1f}/{t['cli_cpu_per_query_ms']:.1f} |")
        print("\nratchet:")
        for v, r in ar["ratchet"].items():
            print(f"- {v}: residual (no rule) {r['residual_total']} {r['residual_no_rule']}; "
                  f"answers == gold {r['answered_equal_gold']}, answers != gold {r['answered_not_gold']} "
                  f"of {r['n']}")
        print("\nrule correction:", json.dumps(ar["rule_correction"]))
    nc = load(d, "negative_controls.json")
    if nc:
        print("\n### Verifier negative controls\n")
        print("| control | verdict | failing checks |")
        print("|---|---|---|")
        for k, v in nc.items():
            print(f"| {k}{' (citation-only)' if v['skip_replay'] else ''} | {v['verdict']} | "
                  f"{', '.join(v['failing']) or '-'} |")
    for n in ("repro_short.json", "repro_full.json"):
        r = load(d, n)
        if r:
            print(f"\n### {n}\n```\n{json.dumps(r, indent=1)}\n```")


if __name__ == "__main__":
    main()
