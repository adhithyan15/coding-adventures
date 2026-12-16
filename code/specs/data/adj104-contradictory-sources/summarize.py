"""Print every FINDINGS table (markdown) from results/*.json.

    python summarize.py results/
"""
import json
import os
import sys


def load(d, n):
    p = os.path.join(d, n)
    return json.load(open(p)) if os.path.exists(p) else None


def pct(a, n):
    return f"{100 * a / max(n, 1):.1f}%"


def cell(t):
    n = t["n"]
    ab = t["abstain_ok"] + t["abstain_missed"]
    return (f"{t['correct']} ({pct(t['correct'], n)}) | **{t['WRONG']}** ({pct(t['WRONG'], n)}) | "
            f"{ab} ({t['abstain_ok']} right, {t['abstain_missed']} missed)")


def mean(xs):
    return sum(xs) / max(len(xs), 1)


def q1(ev):
    print(f"### Q1 headline: all {ev['n_queries']} queries, reference = P1 (reliability) applied to "
          "the true claims\n")
    print("| arm | correct | WRONG | abstained |")
    print("|---|---|---|---|")
    rows = [("X + CPU rulebook (extract, don't resolve), ungated", ev["X"]["P1_reliability"]),
            ("X + rulebook, gated by the verifier's symbolic checks",
             ev["X"]["P1_reliability_gated"]),
            ("S1 silent resolve (trained on P1 answers), ungated", ev["S"]["S1_vs_P1_reliability"]),
            ("S1 gated by the CPU rulebook check", ev["S"]["S1_gated"]),
            ("G generic char LM extractor + rulebook, ungated", ev["G"]["G_P1"]),
            ("G + the same symbolic gate", ev["G"]["G_P1_gated"])]
    for name, t in rows:
        print(f"| {name} | " + cell(t["ALL"]) + " |")
    print(f"\nverifier gate rejections: X {ev['X']['P1_reliability_gate_rejections']}, "
          f"S1 {ev['S']['S1_gate_rejections']}; G queries with an unparseable output "
          f"(abstained, typed invalid_output): {ev['G']['invalid_outputs_queries']}")
    print("\n### Q1 per condition (correct | WRONG | abstained)\n")
    print("| condition | n | X ungated | X gated | S1 ungated | G ungated |")
    print("|---|---:|---|---|---|---|")
    for c in ev["conds"]:
        x, xg = ev["X"]["P1_reliability"][c], ev["X"]["P1_reliability_gated"][c]
        s, g = ev["S"]["S1_vs_P1_reliability"][c], ev["G"]["G_P1"][c]

        def short(t):
            return (f"{t['correct']} / **{t['WRONG']}** / "
                    f"{t['abstain_ok'] + t['abstain_missed']}")
        print(f"| {c} | {x['n']} | {short(x)} | {short(xg)} | {short(s)} | {short(g)} |")
    print("\nReference mix (P1): " + json.dumps(ev["gold_mix"]["P1_reliability"]))
    print("\nTyped abstention (X): of the abstentions that were right, the reason also matched "
          f"the reference in {ev['X']['P1_reliability']['ALL']['reason_match']} of "
          f"{ev['X']['P1_reliability']['ALL']['abstain_ok']}.")
    print("\n### Q1 traceability of wrong answers\n")
    xa, sa = ev["X_wrong_analysis_P1"], ev["S"]["S1_wrong_analysis"]
    print("| | wrong answers | disputed premise visible in the record | caught by the "
          "CPU gate |")
    print("|---|---:|---|---|")
    print(f"| X + rulebook | {xa.get('wrong', 0)} | claims, bytes, tags and winner listed for "
          f"every wrong answer (bad sentence listed: {xa.get('bad_sentence_listed_in_record', 0)}"
          f"/{xa.get('wrong', 0)}; dispute flag set: {xa.get('disputed_flag_in_record', 0)}) | "
          f"{xa.get('caught_by_symbolic_gate', 0)} |")
    print(f"| S1 silent | {sa.get('wrong', 0)} | competing claims listed in record: "
          f"{sa.get('claims_listed_in_record', 0)}/{sa.get('wrong', 0)}; wrong answers on "
          f"documents that contain a real conflict: {sa.get('disputed_doc', 0)} | "
          f"{sa.get('caught_by_cpu_gate', 0)} |")
    x = ev["X_extraction"]
    print(f"\nExtractor X, per candidate sentence ({x['sentences']}): strict label accuracy "
          f"{x['strict_acc']:.4f}, claim-level (none/unmapped merged) {x['claim_acc']:.4f}")
    print("\n| condition | X strict | X claim-level |")
    print("|---|---:|---:|")
    for c, v in x["per_cond"].items():
        print(f"| {c} | {v['strict']:.3f} | {v['claim']:.3f} |")
    f = ev["policy_flip"]
    print("\n### Q1 policy flip: P1 (registry beats rumor) -> P2 (latest wins)\n")
    print("| | weights retrained | changed outputs | predicted in advance | correct under the new "
          "policy | wrong under the new policy | collateral correct->wrong |")
    print("|---|---|---:|---|---:|---:|---:|")
    print(f"| X + rulebook: swap the policy file | no | {f['X']['changed_outputs']} | "
          f"{f['X']['predicted_from_stored_claims']} predicted from stored claims "
          f"(equal sets: {f['X']['predicted_equals_actual']}) | "
          f"{f['X']['correct_after_flip']} | {f['X']['wrong_after_flip']} | "
          f"{f['X']['collateral_correct_to_wrong']} |")
    s = f["S"]
    print(f"| S silent, no retraining (S1 scored against P2) | no | n/a | n/a | "
          f"{s['S1_correct_under_P2_gold']} | "
          f"{ev['S']['S1_vs_P2_latest']['ALL']['WRONG']} | n/a |")
    print(f"| S silent, retrained as S2 ({s['train_seconds_S2']:.0f} s) | yes | "
          f"{s['changed_outputs_after_retrain']} | claim-diff heuristic: recall "
          f"{s['predicted_by_claim_diff_recall']:.2f}, precision "
          f"{s['predicted_by_claim_diff_precision']:.2f} | {s['S2_correct_under_P2_gold']} | "
          f"{ev['S']['S2_vs_P2_latest']['ALL']['WRONG']} | "
          f"{s['S2_correct_to_wrong_vs_S1']} |")


def agg(rows, keys):
    return {k: sum(r[k] for r in rows) for k in keys}


def q2(co):
    print("\n### Q2 correction loop\n")
    print(f"Replay corpus: {co['corpus_outputs']} outputs (one document can carry several "
          f"queries); full X replay {co['x_full_replay_seconds']:.1f} s.\n")
    E, R = co["E"], co["R"]
    print(f"Class E (extractor mis-extracted a claim): {E['n']} disputes "
          f"(of {co['E_candidates']} wrong outputs available)")
    print(f"Class R (reviewer disputes the resolution): {R['n']} disputes\n")
    print("| mechanism | n | fixed | outputs changed per fix (mean / max) | predicted in advance "
          "| collateral correct->wrong | wrong->correct (others) | same-doc changes | "
          "paraphrase transfer (correct before -> after) |")
    print("|---|---:|---:|---|---|---:|---:|---:|---|")
    a = E["a"]
    n = len(a)
    if n:
        print(f"| **E-a: signed claim override** (no weights) | {n} | "
              f"{sum(r['fixed'] for r in a)} | {mean([r['changed'] for r in a]):.2f} / "
              f"{max(r['changed'] for r in a)} | exact: "
              f"{sum(r['predicted_equals_actual'] for r in a)}/{n}; index superset holds "
              f"{sum(r['actual_subset_of_index'] for r in a)}/{n} | "
              f"{sum(r['c2w'] for r in a)} | {sum(r['w2c'] for r in a)} | "
              f"{sum(r['same_doc_changed'] for r in a)} | "
              f"{sum(r['paraphrase_ok_after'] for r in a)}/{sum(r['paraphrases'] for r in a)} "
              "after (override is keyed on the input hash) |")
    for nm in E["b"]:
        b = E["b"][nm]
        print(f"| E-b: fine-tune X ({nm}), ship | {len(b)} | {sum(r['fixed'] for r in b)} | "
              f"{mean([r['changed'] for r in b]):.1f} / {max(r['changed'] for r in b)} | no | "
              f"{sum(r['c2w'] for r in b)} | {sum(r['w2c'] for r in b)} | "
              f"{sum(r['same_doc_changed'] for r in b)} | "
              f"{sum(r['para_ok_before'] for r in b)} -> {sum(r['para_ok_after'] for r in b)} "
              f"of {sum(r['paraphrases'] for r in b)} |")
        c = E["c"][nm]
        sh = [r for r in c if r["shipped"]]
        print(f"| E-c: fine-tune X ({nm}) + full replay diff, ship only if 0 correct->wrong | "
              f"{len(c)} | {len(sh)} shipped | {mean([r['changed'] for r in c]):.1f} / "
              f"{max(r['changed'] for r in c)} (all enumerated by the diff) | after the fact, 100% "
              f"of the corpus | {sum(r['c2w'] for r in sh)} shipped | "
              f"{sum(r['w2c'] for r in sh)} | {sum(r['same_doc_changed'] for r in sh)} | "
              f"{sum(r['para_ok_before'] for r in sh)} -> {sum(r['para_ok_after'] for r in sh)} "
              f"of {sum(r['paraphrases'] for r in sh)} |")
    a = R["a"]
    n = len(a)
    if n:
        print(f"| **R-a: signed precedence override** (no weights) | {n} | "
              f"{sum(r['fixed'] for r in a)} | {mean([r['changed'] for r in a]):.2f} / "
              f"{max(r['changed'] for r in a)} | changed set within the (document, name) slot set: "
              f"{sum(r['predicted_equals_actual'] for r in a)}/{n} | {sum(r['c2w'] for r in a)} | "
              f"{sum(r['w2c'] for r in a)} | {sum(r['same_doc_changed'] for r in a)} | "
              f"{sum(r['paraphrase_ok_after'] for r in a)}/{sum(r['paraphrases'] for r in a)} "
              "after (keyed on the input hash) |")
    for nm in R["b"]:
        b = R["b"][nm]
        print(f"| R-b: fine-tune silent S1 ({nm}), ship | {len(b)} | "
              f"{sum(r['fixed'] for r in b)} | {mean([r['changed'] for r in b]):.1f} / "
              f"{max(r['changed'] for r in b)} | no | {sum(r['c2w'] for r in b)} | "
              f"{sum(r['w2c'] for r in b)} | {sum(r['same_doc_changed'] for r in b)} | "
              f"{sum(r['para_ok_before'] for r in b)} -> {sum(r['para_ok_after'] for r in b)} "
              f"of {sum(r['paraphrases'] for r in b)} |")
        c = R["c"][nm]
        sh = [r for r in c if r["shipped"]]
        print(f"| R-c: fine-tune S1 ({nm}) + full replay diff, ship only if 0 correct->wrong | "
              f"{len(c)} | {len(sh)} shipped | {mean([r['changed'] for r in c]):.1f} / "
              f"{max(r['changed'] for r in c)} | after the fact | {sum(r['c2w'] for r in sh)} "
              f"shipped | {sum(r['w2c'] for r in sh)} | {sum(r['same_doc_changed'] for r in sh)} "
              f"| {sum(r['para_ok_before'] for r in sh)} -> {sum(r['para_ok_after'] for r in sh)}"
              f" of {sum(r['paraphrases'] for r in sh)} |")
    if E["a"]:
        print(f"\nE-a records re-verified by the full verifier (replay on): "
              f"{sum(r['verifier_verified'] for r in E['a'])}/{len(E['a'])}; records "
              f"byte-identical outside the changed set: mean "
              f"{mean([r['records_byte_identical'] for r in E['a']]):.1f} of {co['corpus_outputs']}"
              f"; override apply+full-corpus recompute {mean([r['seconds'] for r in E['a']]):.2f} s "
              f"(the diff itself needs no model: prediction from stored claims).")
    if R["a"]:
        print(f"R-a records re-verified: {sum(r['verifier_verified'] for r in R['a'])}/{len(R['a'])}")
    for nm in E["b"]:
        print(f"fine-tune {nm}: full-corpus replay of the changed model "
              f"{mean([r['replay_seconds'] for r in E['b'][nm]]):.1f} s per candidate fix (X), "
              f"{mean([r['replay_seconds'] for r in R['b'][nm]]) if nm in R['b'] and R['b'][nm] else 0:.1f}"
              " s (S1)")
    print("\nWhat the mis-extractions were (class E, first 12):\n")
    for cs in E["causes"][:12]:
        for c in cs[:2]:
            print(f"- {c[0]}: `{c[1]}` truth={json.dumps(c[2])} extracted={json.dumps(c[3])}")


def q3(ev):
    print("\n### Q3 closed-output extractor vs generic LM (sentence-level extraction, "
          f"{ev['Q3']['X_constrained']['n_outputs']} outputs)\n")
    print("| arm | parameters | validity (parses) | hallucinated output chars (outputs with any) "
          "| strict label accuracy | claim-level accuracy |")
    print("|---|---:|---:|---|---:|---:|")
    for k, nm in (("X_constrained", "X closed vocabulary, constrained decoding"),
                  ("X_unconstrained_decoding", "X weights, grammar mask OFF"),
                  ("G_generic_lm", "G generic char LM, same structured output")):
        q = ev["Q3"][k]
        print(f"| {nm} | {q['params']:,} | {q['validity']:.4f} | {q['hallucinated_chars']} "
              f"({q['outputs_with_hallucination']}) | {q['strict_acc']:.4f} | "
              f"{q['claim_acc']:.4f} |")
    print("\nper-condition claim-level accuracy:\n")
    print("| condition | X constrained | X unconstrained | G |")
    print("|---|---:|---:|---:|")
    for c in ev["Q3"]["X_constrained"]["per_cond"]:
        print(f"| {c} | {ev['Q3']['X_constrained']['per_cond'][c]['claim']:.3f} | "
              f"{ev['Q3']['X_unconstrained_decoding']['per_cond'][c]['claim']:.3f} | "
              f"{ev['Q3']['G_generic_lm']['per_cond'][c]['claim']:.3f} |")
    print("\nFinal training loss and wall time: " + ", ".join(
        f"{k} loss {ev['final_loss'][k]:.3f} ({ev['train_seconds'][k]:.0f} s, "
        f"{ev['steps'][k]} steps)" for k in ev["final_loss"]))


def cost(c):
    print("\n### CPU cost per query, batch 1 (idle machine)\n")
    print("| path | wall | CPU | forward passes | FLOPs (XLA cost analysis x passes) | params |")
    print("|---|---:|---:|---:|---:|---:|")
    p = c["params"]
    k = "X_extract_resolve_record_no_hash"
    print(f"| X extract + rulebook + record | {1e3 * c[k]['wall_s']:.1f} ms | "
          f"{1e3 * c[k]['cpu_s']:.1f} ms | {c['X_forward_passes_per_query']:.1f} "
          f"({c['X_candidate_sentences_per_query']:.1f} sentences) | "
          f"{c['X_flops_per_query'] / 1e9:.2f} GFLOP | {p['X']:,} |")
    k = "X_extract_resolve_record_with_logits_hash"
    print(f"| X + logits hashes for replay | {1e3 * c[k]['wall_s']:.1f} ms | "
          f"{1e3 * c[k]['cpu_s']:.1f} ms | | | |")
    print(f"| X rulebook alone (Python) | {1e6 * c['rulebook_python_per_query']['wall_s']:.0f} us "
          f"| {1e6 * c['rulebook_python_per_query']['cpu_s']:.0f} us | 0 | 0 | none |")
    print(f"| X verify, citation/support only | {1e3 * c['X_verify_citation_only']['wall_s']:.2f} ms "
          f"| {1e3 * c['X_verify_citation_only']['cpu_s']:.2f} ms | 0 | 0 | none |")
    print(f"| X verify, full replay | {1e3 * c['X_verify_full_replay']['wall_s']:.1f} ms | "
          f"{1e3 * c['X_verify_full_replay']['cpu_s']:.1f} ms | | | |")
    print(f"| G generic LM extract + rulebook | {1e3 * c['G_extract_resolve']['wall_s']:.1f} ms | "
          f"{1e3 * c['G_extract_resolve']['cpu_s']:.1f} ms | {c['G_forward_passes_per_query']:.1f} "
          f"| {c['G_flops_per_query'] / 1e9:.2f} GFLOP | {p['G']:,} |")
    print(f"| S silent resolve + record | {1e3 * c['S_resolve_record_no_hash']['wall_s']:.1f} ms | "
          f"{1e3 * c['S_resolve_record_no_hash']['cpu_s']:.1f} ms | "
          f"{c['S_forward_passes_per_query']:.1f} | {c['S_flops_per_query'] / 1e9:.2f} GFLOP | "
          f"{p['S1']:,} |")


def negs(nc):
    print("\n### Verifier negative controls\n")
    print("| control | verdict | failing checks |")
    print("|---|---|---|")
    for k, v in nc.items():
        if k.startswith("_"):
            continue
        print(f"| {k} | {v['verdict']} | {', '.join(v['failing']) or 'none'} |")


def adj(a):
    print("\n### ADJ rulebook (real adj-lang-cli), positive-claim documents\n")
    print(f"claims from: {a['source']}; negation documents skipped: {a['skipped_negation']}\n")
    print("| policy | queries | ADJ == Python rulebook | bad citations | CLI wall / CPU per query |")
    print("|---|---:|---:|---:|---|")
    for k, v in a["per_policy"].items():
        print(f"| {k} | {v['n']} | {v['adj_equals_python']} | {v['bad_citations']} | "
              f"{v['cli_wall_ms_per_query']:.1f} ms / {v['cli_cpu_ms_per_query']:.1f} ms |")


def main():
    d = sys.argv[1]
    ev, co = load(d, "eval_s0.json"), load(d, "corrections_s0.json")
    if ev:
        q1(ev)
    if co:
        q2(co)
    if ev:
        q3(ev)
    nc = load(d, "negative_controls.json")
    if nc:
        negs(nc)
    c = load(d, "cost_clean.json")
    if c:
        cost(c)
    for name in ("repro_replay.json", "repro_short.json", "repro_full.json"):
        r = load(d, name)
        if r:
            print(f"\n{name}: " + json.dumps({k: v for k, v in r.items()}, indent=None)[:900])
    a = load(d, "adj_arm.json")
    if a:
        adj(a)


if __name__ == "__main__":
    main()
