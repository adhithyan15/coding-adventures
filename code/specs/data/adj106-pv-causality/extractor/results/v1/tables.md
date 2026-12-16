### Model and cost

* parameters: 677,707; arch {'D': 128, 'FF': 512, 'KCONV': 5, 'NC': 37, 'NH': 4, 'NL': 3, 'NLAB': 75, 'W': 320}; steps 4500; weights `6531b7ba28a801c651034359de3cbeeac9d163aa538bc6ac2133895b7513544b`
* training wall time: 99 min (shared box, one pinned core)
* peak RSS of the evaluation process: 352 MB
* inference (cold cache, model + decode + gate + rulebook, one core): phee: 10 ms/doc (133 B, 78 ms/KB); real_naranjo: 632 ms/doc (14622 B, 44 ms/KB); template: 40 ms/doc (865 B, 48 ms/KB)
* selected checkpoint: step 4000, thresholds {'item': 0.9, 'other': 0.2}

### Checkpoint selection (validation)

| step | item F1 template | item F1 real | other F1 PHEE | score |
|---|---|---|---|---|
| 500 | 0.486 | 0.410 | 0.306 | 0.401 |
| 1000 | 0.636 | 0.506 | 0.211 | 0.451 |
| 1500 | 0.722 | 0.566 | 0.250 | 0.513 |
| 2000 | 0.842 | 0.595 | 0.233 | 0.557 |
| 2500 | 0.853 | 0.648 | 0.213 | 0.571 |
| 3000 | 0.876 | 0.618 | 0.239 | 0.578 |
| 3500 | 0.904 | 0.620 | 0.294 | 0.606 |
| 4000 | 0.888 | 0.701 | 0.282 | 0.624 |
| 4500 | 0.905 | 0.620 | 0.295 | 0.607 |

### Span P / R / F1 per predicate variant, test splits (overlap | exact F1)

**phee** (968 docs, scope: all but Naranjo items); micro overlap P/R/F1 = 0.257/0.316/0.283; micro exact F1 = 0.104

| class | tp | fp | fn | P | R | F1 overlap | F1 exact |
|---|---|---|---|---|---|---|---|
| ae_mention | 672 | 2416 | 222 | 0.218 | 0.752 | 0.338 | 0.053 |
| dose=amount | 5 | 5 | 104 | 0.500 | 0.046 | 0.084 | 0.000 |
| dose=frequency | 0 | 0 | 29 | - | 0.000 | - | - |
| drug_ae_link=present | 89 | 172 | 788 | 0.341 | 0.101 | 0.156 | 0.128 |
| drug_mention=suspect | 344 | 927 | 714 | 0.271 | 0.325 | 0.295 | 0.133 |
| drug_mention=therapeutic | 0 | 0 | 160 | - | 0.000 | - | - |
| duration | 0 | 0 | 30 | - | 0.000 | - | - |
| route | 0 | 0 | 158 | - | 0.000 | - | - |
| subject_age | 87 | 29 | 66 | 0.750 | 0.569 | 0.647 | 0.565 |
| subject_disorder=indication | 28 | 114 | 297 | 0.197 | 0.086 | 0.120 | 0.026 |
| subject_disorder=subject | 0 | 0 | 72 | - | 0.000 | - | - |
| subject_sex | 61 | 53 | 74 | 0.535 | 0.452 | 0.490 | 0.450 |
| time_to_onset | 0 | 0 | 75 | - | 0.000 | - | - |

**real_naranjo** (18 docs, scope: Naranjo items only); micro overlap P/R/F1 = 0.794/0.794/0.794; micro exact F1 = 0.766

| class | tp | fp | fn | P | R | F1 overlap | F1 exact |
|---|---|---|---|---|---|---|---|
| alternative_causes=absent | 13 | 4 | 0 | 0.765 | 1.000 | 0.867 | 0.800 |
| alternative_causes=present | 0 | 4 | 4 | 0.000 | 0.000 | 0.000 | 0.000 |
| dechallenge=positive | 15 | 6 | 1 | 0.714 | 0.938 | 0.811 | 0.811 |
| dose_response=yes | 3 | 0 | 1 | 1.000 | 0.750 | 0.857 | 0.857 |
| objective_evidence=yes | 12 | 1 | 2 | 0.923 | 0.857 | 0.889 | 0.889 |
| placebo_given=no_reaction | 0 | 0 | 2 | - | 0.000 | - | - |
| previous_similar_reaction=no | 0 | 0 | 1 | - | 0.000 | - | - |
| previous_similar_reaction=yes | 0 | 0 | 2 | - | 0.000 | - | - |
| prior_literature_reports=yes | 11 | 4 | 4 | 0.733 | 0.733 | 0.733 | 0.733 |
| rechallenge=not_done | 13 | 1 | 1 | 0.929 | 0.929 | 0.929 | 0.857 |
| rechallenge=positive | 1 | 1 | 3 | 0.500 | 0.250 | 0.333 | 0.333 |
| temporal_sequence=compatible | 17 | 1 | 1 | 0.944 | 0.944 | 0.944 | 0.889 |

**real_narrative_only** (18 docs, scope: Naranjo items only); micro overlap P/R/F1 = 0.000/0.000/0.000; micro exact F1 = 0.000

| class | tp | fp | fn | P | R | F1 overlap | F1 exact |
|---|---|---|---|---|---|---|---|
| alternative_causes=absent | 0 | 0 | 13 | - | 0.000 | - | - |
| alternative_causes=present | 0 | 4 | 4 | 0.000 | 0.000 | 0.000 | 0.000 |
| dechallenge=positive | 0 | 4 | 16 | 0.000 | 0.000 | 0.000 | 0.000 |
| dose_response=yes | 0 | 0 | 4 | - | 0.000 | - | - |
| objective_evidence=yes | 0 | 0 | 14 | - | 0.000 | - | - |
| placebo_given=no_reaction | 0 | 0 | 2 | - | 0.000 | - | - |
| previous_similar_reaction=no | 0 | 0 | 1 | - | 0.000 | - | - |
| previous_similar_reaction=yes | 0 | 0 | 2 | - | 0.000 | - | - |
| prior_literature_reports=yes | 0 | 4 | 15 | 0.000 | 0.000 | 0.000 | 0.000 |
| rechallenge=not_done | 0 | 0 | 14 | - | 0.000 | - | - |
| rechallenge=positive | 0 | 1 | 4 | 0.000 | 0.000 | 0.000 | 0.000 |
| temporal_sequence=compatible | 0 | 2 | 18 | 0.000 | 0.000 | 0.000 | 0.000 |

**template** (157 docs, scope: all predicates); micro overlap P/R/F1 = 0.473/0.531/0.500; micro exact F1 = 0.358

| class | tp | fp | fn | P | R | F1 overlap | F1 exact |
|---|---|---|---|---|---|---|---|
| ae_mention | 122 | 524 | 86 | 0.189 | 0.587 | 0.286 | 0.066 |
| alternative_causes=absent | 71 | 0 | 13 | 1.000 | 0.845 | 0.916 | 0.813 |
| alternative_causes=present | 35 | 2 | 4 | 0.946 | 0.897 | 0.921 | 0.868 |
| dechallenge=positive | 79 | 1 | 24 | 0.988 | 0.767 | 0.863 | 0.743 |
| dose=amount | 5 | 3 | 20 | 0.625 | 0.200 | 0.303 | 0.061 |
| dose=frequency | 0 | 0 | 7 | - | 0.000 | - | - |
| drug_ae_link=present | 42 | 82 | 165 | 0.339 | 0.203 | 0.254 | 0.187 |
| drug_level_toxic=not_toxic | 12 | 2 | 8 | 0.857 | 0.600 | 0.706 | 0.529 |
| drug_mention=concomitant | 0 | 0 | 8 | - | 0.000 | - | - |
| drug_mention=suspect | 69 | 239 | 165 | 0.224 | 0.295 | 0.255 | 0.063 |
| duration | 0 | 0 | 6 | - | 0.000 | - | - |
| objective_evidence=yes | 76 | 1 | 10 | 0.987 | 0.884 | 0.933 | 0.896 |
| previous_similar_reaction=no | 22 | 0 | 13 | 1.000 | 0.629 | 0.772 | 0.737 |
| prior_literature_reports=no | 9 | 0 | 12 | 1.000 | 0.429 | 0.600 | 0.333 |
| prior_literature_reports=yes | 12 | 1 | 13 | 0.923 | 0.480 | 0.632 | 0.526 |
| rechallenge=not_done | 9 | 0 | 13 | 1.000 | 0.409 | 0.581 | 0.581 |
| rechallenge=positive | 30 | 0 | 1 | 1.000 | 0.968 | 0.984 | 0.820 |
| route | 0 | 0 | 34 | - | 0.000 | - | - |
| subject_age | 76 | 13 | 8 | 0.854 | 0.905 | 0.879 | 0.763 |
| subject_disorder=indication | 17 | 55 | 81 | 0.236 | 0.173 | 0.200 | 0.059 |
| subject_disorder=subject | 0 | 0 | 14 | - | 0.000 | - | - |
| subject_sex | 55 | 32 | 25 | 0.632 | 0.688 | 0.659 | 0.575 |
| temporal_sequence=compatible | 119 | 4 | 9 | 0.967 | 0.930 | 0.948 | 0.821 |
| time_to_onset | 0 | 0 | 22 | - | 0.000 | - | - |

### Naranjo item accuracy (test)

| tier | accuracy (dk = not reported) | recall on gold yes/no | precision of reported | correct | wrong | missed | spurious |
|---|---|---|---|---|---|---|---|
| real_naranjo | 0.825 | 0.774 | 0.923 | 72 | 5 | 16 | 1 |
| real_narrative_only | 0.341 | 0.118 | 0.786 | 11 | 2 | 80 | 1 |
| template | 0.935 | 0.815 | 0.991 | 450 | 4 | 98 | 0 |

### Category right / wrong / abstain (test)

| tier | n | gold answerable | right | wrong | abstain | selective acc. | coverage | gold abstain: correct abstain / false answer |
|---|---|---|---|---|---|---|---|---|
| real_naranjo | 18 | 17 | 11 | 1 | 5 | 0.917 | 0.706 | 1 / 0 |
| real_narrative_only | 18 | 17 | 0 | 0 | 17 | - | 0.000 | 1 / 0 |
| template | 157 | 100 | 48 | 3 | 49 | 0.941 | 0.510 | 57 / 0 |

### Risk-coverage (confidence = weakest admitted item span score)

**real_naranjo**: tau 0.0: coverage 0.67, risk 0.08; tau 0.3: coverage 0.67, risk 0.08; tau 0.5: coverage 0.67, risk 0.08; tau 0.6: coverage 0.67, risk 0.08; tau 0.7: coverage 0.67, risk 0.08; tau 0.8: coverage 0.67, risk 0.08; tau 0.9: coverage 0.67, risk 0.08; tau 0.95: coverage 0.44, risk 0.12; tau 0.99: coverage 0.00, risk -

**real_narrative_only**: tau 0.0: coverage 0.00, risk -; tau 0.3: coverage 0.00, risk -; tau 0.5: coverage 0.00, risk -; tau 0.6: coverage 0.00, risk -; tau 0.7: coverage 0.00, risk -; tau 0.8: coverage 0.00, risk -; tau 0.9: coverage 0.00, risk -; tau 0.95: coverage 0.00, risk -; tau 0.99: coverage 0.00, risk -

**template**: tau 0.0: coverage 0.32, risk 0.06; tau 0.3: coverage 0.32, risk 0.06; tau 0.5: coverage 0.32, risk 0.06; tau 0.6: coverage 0.32, risk 0.06; tau 0.7: coverage 0.32, risk 0.06; tau 0.8: coverage 0.32, risk 0.06; tau 0.9: coverage 0.32, risk 0.06; tau 0.95: coverage 0.20, risk 0.10; tau 0.99: coverage 0.06, risk 0.22

### Failure modes (test)

**real_naranjo**: {"abstained:contradiction": 4, "abstained:key_fact_not_reported": 1, "wrong_category:missed_item": 1}; abstain reasons {"contradiction": 4, "key_fact_not_reported": 2, "low_confidence": 0, "no_subject": 0}; gold abstain reasons {"None": 17, "key_fact_not_reported": 1}

**real_narrative_only**: {"abstained:key_fact_not_reported": 17}; abstain reasons {"contradiction": 0, "key_fact_not_reported": 18, "low_confidence": 0, "no_subject": 0}; gold abstain reasons {"None": 17, "key_fact_not_reported": 1}

**template**: {"abstained:key_fact_not_reported": 11, "abstained:no_subject": 38, "wrong_category:missed_item": 3}; abstain reasons {"contradiction": 1, "key_fact_not_reported": 45, "low_confidence": 0, "no_subject": 60}; gold abstain reasons {"None": 100, "contradiction": 4, "key_fact_not_reported": 52, "no_subject": 1}

### Citation validity (extractor candidates, before the gate)

* phee: 5008/5008 = 1.0000; gate rejections: 0
* real_naranjo: 6724/6724 = 1.0000; gate rejections: 0
* real_narrative_only: 4022/4022 = 1.0000; gate rejections: 0
* template: 1819/1819 = 1.0000; gate rejections: 0

### Replay (inference)

{"phee": {"identical": true, "n": 300}, "real_naranjo": {"identical": true, "n": 18}, "template": {"identical": true, "n": 157}}

### Replay (training, two full runs)

bit identical: True; checkpoints equal: 9/9; final f5debf6127f006d44e4dc1e20c1d695d7f4d024c6d47b2c8b85bf20d85a7c40d vs f5debf6127f006d44e4dc1e20c1d695d7f4d024c6d47b2c8b85bf20d85a7c40d

Short runs (150 steps): deterministic flags identical True; default flags identical True; det == default True

### Negative controls

all as expected: True; 76 controls; baseline VERIFIED

| control | verdict | failing checks |
|---|---|---|
| abstention_removed | REJECTED | f.contradiction, g.decision, h.replay |
| answer_turned_into_abstention | REJECTED | g.decision, h.replay |
| candidate_score_changed_replay | REJECTED | g.decision, h.replay |
| category_flipped | REJECTED | g.decision, h.replay |
| contradiction_admitted_and_answered | REJECTED | e.gate, f.contradiction, g.rulebook_trace, g.decision, h.replay |
| deep_json_rejected_at_read | REJECTED | x.unreadable |
| dev_zero_read_is_capped | REJECTED | x.unreadable |
| dupkey_json_rejected_at_read | REJECTED | x.unreadable |
| duplicate_override_index_ignored | REJECTED | - |
| evil_rulebook_not_executed | REJECTED | c.rulebook, h.replay |
| extra_key_extractor | REJECTED | x.structure |
| extra_key_in_decision | REJECTED | x.structure |
| extra_key_in_fact | REJECTED | x.structure |
| extra_key_model | REJECTED | x.structure |
| extra_key_top_level | REJECTED | x.structure |
| facts_not_a_list_of_objects | REJECTED | x.structure |
| forged_kind_expect_kind | REJECTED | c.kind |
| forged_kind_no_pins_is_not_a_pass | UNREPLAYED | - |
| forged_kind_with_pins | REJECTED | c.kind |
| forged_training_arch_with_train_meta_anchor | REJECTED | h.replay |
| forged_training_arch_without_anchor_is_reported_unverified | VERIFIED | - |
| forged_unscored_candidate_inject | REJECTED | h.replay |
| hostile_decision_types | REJECTED | x.structure |
| hostile_nested_types | REJECTED | x.structure |
| hostile_unhashable_predicate | REJECTED | d.facts, e.gate, x.exception |
| infinity_json_rejected_at_read | REJECTED | x.unreadable |
| input_edited_one_byte | REJECTED | b.input |
| item_answer_edited | REJECTED | g.rulebook_trace, h.replay |
| item_polarity_negated | REJECTED | d.facts, e.gate, g.rulebook_trace, g.decision, h.replay |
| item_states_edited | REJECTED | e.gate, h.replay |
| key_fact_removed_still_answered | REJECTED | e.gate, g.rulebook_trace, g.decision, h.replay |
| mention_polarity_flipped | REJECTED | e.gate, h.replay |
| minconf_genuine_record_with_matching_anchor | VERIFIED | - |
| minconf_genuine_record_wrong_anchor | REJECTED | g.min_conf |
| nan_json_rejected_at_read | REJECTED | x.unreadable |
| negative_offset | REJECTED | d.facts, e.gate, h.replay |
| no_operator_thresholds | REJECTED | h.replay |
| offsets_are_booleans | REJECTED | d.facts, e.gate, h.replay |
| override_deleted_from_record | REJECTED | e.overrides, e.gate, h.replay |
| override_index_resigned_differently | REJECTED | e.overrides, e.gate, h.replay |
| override_record_with_operator_file_and_keys | VERIFIED | - |
| override_record_without_operator_file | REJECTED | e.overrides, e.gate, h.replay |
| override_signature_forged | REJECTED | e.overrides, h.replay |
| override_unknown_signer | REJECTED | e.overrides, h.replay |
| override_with_demo_keys_never_exits_zero | DEMO_KEYS | - |
| override_without_keys | REJECTED | e.keys, e.overrides, e.gate, h.replay |
| phrase_rule_one_byte_pattern_is_linear | BOUNDED | - |
| pinned_code_hash_mismatch | REJECTED | c.code |
| pinned_weights_hash_mismatch | REJECTED | c.weights |
| predicate_outside_vocabulary | REJECTED | d.facts, e.gate, g.rulebook_trace, g.decision, h.replay |
| quote_changed | REJECTED | d.facts, e.gate, h.replay |
| rec_minconf_down | REJECTED | g.min_conf |
| rec_minconf_inf | REJECTED | x.structure |
| rec_minconf_nan_anchor | REJECTED | x.min_conf |
| rec_minconf_up | REJECTED | g.min_conf |
| record_code_hash_forged | REJECTED | c.code, h.replay |
| record_for_another_document | REJECTED | b.input |
| record_missing_fields | REJECTED | x.structure |
| record_pipeline_hash_forged | REJECTED | c.pipeline, h.replay |
| record_rulebook_hash_forged | REJECTED | c.rulebook, h.replay |
| record_thresholds_lowered | REJECTED | h.replay |
| record_weights_hash_forged | REJECTED | c.weights, h.replay |
| replay_skipped_but_weights_wrong | REJECTED | c.weights |
| rulebook_file_modified | REJECTED | c.rulebook, h.replay |
| rulebook_score_edited | REJECTED | g.rulebook_trace, h.replay |
| schema_wrong | REJECTED | x.structure |
| self_hash_not_refreshed | REJECTED | a.self_hash, g.decision, h.replay |
| span_past_end_of_input | REJECTED | d.facts, e.gate, h.replay |
| span_shifted_by_one | REJECTED | d.facts, e.gate, h.replay |
| untampered_record | VERIFIED | - |
| untampered_record_skip_replay_is_not_a_pass | UNREPLAYED | - |
| untampered_with_train_meta_anchor | VERIFIED | - |
| value_outside_vocabulary | REJECTED | d.facts, e.gate, g.rulebook_trace, g.decision, h.replay |
| weights_from_another_checkpoint | REJECTED | c.weights, h.replay |
| weights_perturbed_1e-3 | REJECTED | c.weights, h.replay |
| withheld_edited | REJECTED | h.replay |

lying producer: {"admitted": 1, "candidates": 3, "rejected": ["span_not_input_bytes", "predicate_outside_vocabulary"], "verdict": "UNREPLAYED", "verdict_with_allow_unreplayable": "VERIFIED"}

### Correction locality (pool 413: {'phee': 100, 'real_naranjo': 18, 'template': 295})

| doc | predicate | before | case override: radius / changed / exact / fixed | phrase rule: radius / changed / exact / fixed / others fixed / broken | fine-tune: fixed / other outputs moved / cat right->wrong / cat wrong->right / same-phrase docs fixed |
|---|---|---|---|---|---|
| tpl-106-00079 | temporal_sequence | missing | 1 / 1 / True / True | 1 / 1 / True / True / 0 / 0 | True / 409 / 86 / 9 / 0/0 |
| tpl-106-00132 | dechallenge | missing | 1 / 1 / True / True | 3 / 3 / True / True / 0 / 0 | True / 404 / 30 / 47 / 0/2 |
| tpl-106-00172 | objective_evidence | missing | 1 / 1 / True / True | 19 / 19 / True / True / 0 / 0 | True / 403 / 36 / 33 / 0/18 |
| tpl-106-00206 | rechallenge | missing | 1 / 1 / True / True | 1 / 1 / True / True / 0 / 0 | True / 388 / 22 / 13 / 0/0 |
| tpl-106-00244 | dechallenge | missing | 1 / 1 / True / True | 5 / 5 / True / True / 1 / 0 | True / 405 / 74 / 5 / 0/4 |
| tpl-106-00251 | prior_literature_reports | missing | 1 / 1 / True / True | 1 / 1 / True / True / 0 / 0 | True / 400 / 27 / 24 / 0/0 |
| real-PMC11162294 | rechallenge | missing | 1 / 1 / True / True | 1 / 1 / True / True / 0 / 0 | True / 385 / 33 / 21 / 0/0 |
| real-PMC11807995 | rechallenge | missing | 1 / 1 / True / True | 1 / 1 / True / True / 0 / 0 | True / 378 / 18 / 15 / 0/0 |
| real-PMC12312542 | alternative_causes | wrong_value | 1 / 1 / True / True | 1 / 1 / True / True / 0 / 0 | True / 386 / 55 / 7 / 0/0 |
