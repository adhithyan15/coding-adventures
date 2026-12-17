### v1 versus v2 (test, final template tier, same documents, same layered gold)

Documents: template 157, real 18, PHEE 968. v1 = the committed v1 weights (one label layer, trained on the earlier template tier) re-run by v1's own code with v1's validation-selected thresholds; v2 = the selected v2 checkpoint.

| tier | metric | v1 | v2 |
|---|---|---|---|
| template | item span F1 (overlap) | 0.875 | 0.899 |
| template | item span recall / precision | 0.793 / 0.977 | 0.838 / 0.969 |
| template | all-class micro F1 overlap / exact | 0.448 / 0.323 | 0.679 / 0.505 |
| template | drug_mention=suspect F1 overlap | 0.160 | 0.657 |
| template | ae_mention F1 overlap | 0.266 | 0.507 |
| template | drug_ae_link=present F1 overlap | 0.256 | 0.494 |
| template | Naranjo item accuracy | 0.934 | 0.948 |
| template | category right / wrong / abstain | 44 / 4 / 52 | 79 / 5 / 16 |
| template | coverage of answerable / selective accuracy | 0.480 / 0.917 | 0.840 / 0.940 |
| template | gold-abstain: correct abstain / false answer | 57 / 0 | 56 / 1 |
| template | abstain `no_subject` (all docs) | 60 | 11 |
| template | abstain `key_fact_not_reported` / `contradiction` | 48 / 1 | 60 / 1 |
| real_naranjo | item span F1 (overlap) | 0.794 | 0.815 |
| real_naranjo | category right / wrong / abstain | 11 / 1 / 5 | 11 / 0 / 6 |
| real_naranjo | coverage of answerable / selective accuracy | 0.706 / 0.917 | 0.647 / 1.000 |
| real_narrative_only | category right / wrong / abstain | 0 / 0 / 17 | 0 / 0 / 17 |
| phee | ae_mention F1 overlap (bar 0.6) | 0.338 | 0.550 |
| phee | drug_mention F1 overlap, value-agnostic (bar 0.6) | 0.292 | 0.622 |
| phee | drug_mention=suspect F1 overlap | 0.295 | 0.621 |
| phee | non-item micro F1 overlap / exact | 0.283 / 0.104 | 0.506 / 0.287 |

### Model and cost

* parameters: 677,836; arch {'D': 128, 'FF': 512, 'KCONV': 5, 'NC': 37, 'NH': 4, 'NL': 3, 'NLAB_per_layer': [45, 31], 'W': 320, 'layers': ['item', 'other'], 'version': 2}; steps 4500; weights `eae897910d978f585797a7f0530faac5e0ca96b46f36f8130fecb8ecac1cd612`
* training wall time: 99 min (shared box, one pinned core)
* peak RSS of the evaluation process: 370 MB
* inference (cold cache, model + decode + gate + rulebook, one core): phee: 15 ms/doc (133 B, 114 ms/KB); real_naranjo: 964 ms/doc (14622 B, 67 ms/KB); template: 69 ms/doc (865 B, 81 ms/KB)
* selected checkpoint: step 4000, thresholds {'item': 0.9, 'other': 0.5}

### Checkpoint selection (validation)

| step | item F1 template | item F1 real | other F1 PHEE | score |
|---|---|---|---|---|
| 500 | 0.494 | 0.438 | 0.184 | 0.372 |
| 1000 | 0.711 | 0.573 | 0.275 | 0.519 |
| 1500 | 0.808 | 0.548 | 0.332 | 0.562 |
| 2000 | 0.831 | 0.620 | 0.370 | 0.607 |
| 2500 | 0.874 | 0.627 | 0.419 | 0.640 |
| 3000 | 0.900 | 0.637 | 0.473 | 0.670 |
| 3500 | 0.909 | 0.664 | 0.513 | 0.695 |
| 4000 | 0.903 | 0.769 | 0.517 | 0.730 |
| 4500 | 0.918 | 0.667 | 0.520 | 0.701 |

### Span P / R / F1 per predicate variant, test splits (overlap | exact F1)

**phee** (968 docs, scope: all but Naranjo items); micro overlap P/R/F1 = 0.533/0.482/0.506; micro exact F1 = 0.287

| class | tp | fp | fn | P | R | F1 overlap | F1 exact |
|---|---|---|---|---|---|---|---|
| ae_mention | 666 | 861 | 228 | 0.436 | 0.745 | 0.550 | 0.166 |
| dose=amount | 20 | 19 | 89 | 0.513 | 0.183 | 0.270 | 0.108 |
| dose=frequency | 0 | 0 | 29 | - | 0.000 | - | - |
| drug_ae_link=present | 341 | 179 | 536 | 0.656 | 0.389 | 0.488 | 0.431 |
| drug_mention=suspect | 701 | 498 | 357 | 0.585 | 0.663 | 0.621 | 0.381 |
| drug_mention=therapeutic | 3 | 9 | 157 | 0.250 | 0.019 | 0.035 | 0.000 |
| duration | 0 | 0 | 30 | - | 0.000 | - | - |
| route | 0 | 0 | 158 | - | 0.000 | - | - |
| subject_age | 91 | 20 | 62 | 0.820 | 0.595 | 0.689 | 0.629 |
| subject_disorder=indication | 65 | 87 | 260 | 0.428 | 0.200 | 0.273 | 0.105 |
| subject_disorder=subject | 0 | 0 | 72 | - | 0.000 | - | - |
| subject_sex | 65 | 29 | 70 | 0.691 | 0.481 | 0.568 | 0.515 |
| time_to_onset | 12 | 18 | 63 | 0.400 | 0.160 | 0.229 | 0.095 |

**real_naranjo** (18 docs, scope: Naranjo items only); micro overlap P/R/F1 = 0.807/0.822/0.815; micro exact F1 = 0.713

| class | tp | fp | fn | P | R | F1 overlap | F1 exact |
|---|---|---|---|---|---|---|---|
| alternative_causes=absent | 12 | 1 | 1 | 0.923 | 0.923 | 0.923 | 0.923 |
| alternative_causes=present | 1 | 0 | 3 | 1.000 | 0.250 | 0.400 | 0.400 |
| dechallenge=positive | 16 | 3 | 0 | 0.842 | 1.000 | 0.914 | 0.800 |
| dose_response=yes | 3 | 0 | 1 | 1.000 | 0.750 | 0.857 | 0.857 |
| objective_evidence=yes | 13 | 3 | 1 | 0.812 | 0.929 | 0.867 | 0.667 |
| placebo_given=no_reaction | 0 | 0 | 2 | - | 0.000 | - | - |
| previous_similar_reaction=no | 0 | 0 | 1 | - | 0.000 | - | - |
| previous_similar_reaction=yes | 0 | 0 | 2 | - | 0.000 | - | - |
| prior_literature_reports=no | 0 | 1 | 0 | 0.000 | - | - | - |
| prior_literature_reports=yes | 11 | 8 | 4 | 0.579 | 0.733 | 0.647 | 0.529 |
| rechallenge=not_done | 13 | 1 | 1 | 0.929 | 0.929 | 0.929 | 0.714 |
| rechallenge=positive | 1 | 0 | 3 | 1.000 | 0.250 | 0.400 | 0.400 |
| temporal_sequence=compatible | 18 | 4 | 0 | 0.818 | 1.000 | 0.900 | 0.850 |

**real_narrative_only** (18 docs, scope: Naranjo items only); micro overlap P/R/F1 = 0.000/0.000/0.000; micro exact F1 = 0.000

| class | tp | fp | fn | P | R | F1 overlap | F1 exact |
|---|---|---|---|---|---|---|---|
| alternative_causes=absent | 0 | 1 | 13 | 0.000 | 0.000 | 0.000 | 0.000 |
| alternative_causes=present | 0 | 0 | 4 | - | 0.000 | - | - |
| dechallenge=positive | 0 | 1 | 16 | 0.000 | 0.000 | 0.000 | 0.000 |
| dose_response=yes | 0 | 0 | 4 | - | 0.000 | - | - |
| objective_evidence=yes | 0 | 0 | 14 | - | 0.000 | - | - |
| placebo_given=no_reaction | 0 | 0 | 2 | - | 0.000 | - | - |
| previous_similar_reaction=no | 0 | 0 | 1 | - | 0.000 | - | - |
| previous_similar_reaction=yes | 0 | 0 | 2 | - | 0.000 | - | - |
| prior_literature_reports=no | 0 | 1 | 0 | 0.000 | - | - | - |
| prior_literature_reports=yes | 0 | 6 | 15 | 0.000 | 0.000 | 0.000 | 0.000 |
| rechallenge=not_done | 0 | 1 | 14 | 0.000 | 0.000 | 0.000 | 0.000 |
| rechallenge=positive | 0 | 0 | 4 | - | 0.000 | - | - |
| temporal_sequence=compatible | 0 | 3 | 18 | 0.000 | 0.000 | 0.000 | 0.000 |

**template** (157 docs, scope: all predicates); micro overlap P/R/F1 = 0.660/0.700/0.679; micro exact F1 = 0.505

| class | tp | fp | fn | P | R | F1 overlap | F1 exact |
|---|---|---|---|---|---|---|---|
| ae_mention | 190 | 286 | 83 | 0.399 | 0.696 | 0.507 | 0.200 |
| alternative_causes=absent | 74 | 1 | 10 | 0.987 | 0.881 | 0.931 | 0.742 |
| alternative_causes=present | 39 | 0 | 0 | 1.000 | 1.000 | 1.000 | 0.744 |
| dechallenge=positive | 77 | 5 | 26 | 0.939 | 0.748 | 0.832 | 0.757 |
| dose=amount | 10 | 3 | 15 | 0.769 | 0.400 | 0.526 | 0.368 |
| dose=frequency | 0 | 0 | 7 | - | 0.000 | - | - |
| drug_ae_link=present | 80 | 37 | 127 | 0.684 | 0.386 | 0.494 | 0.420 |
| drug_level_toxic=not_toxic | 17 | 1 | 3 | 0.944 | 0.850 | 0.895 | 0.368 |
| drug_mention=concomitant | 0 | 0 | 8 | - | 0.000 | - | - |
| drug_mention=suspect | 450 | 335 | 135 | 0.573 | 0.769 | 0.657 | 0.495 |
| duration | 0 | 0 | 6 | - | 0.000 | - | - |
| objective_evidence=yes | 79 | 1 | 7 | 0.988 | 0.919 | 0.952 | 0.819 |
| previous_similar_reaction=no | 27 | 1 | 8 | 0.964 | 0.771 | 0.857 | 0.762 |
| prior_literature_reports=no | 10 | 0 | 11 | 1.000 | 0.476 | 0.645 | 0.387 |
| prior_literature_reports=yes | 13 | 3 | 12 | 0.812 | 0.520 | 0.634 | 0.488 |
| rechallenge=not_done | 9 | 0 | 13 | 1.000 | 0.409 | 0.581 | 0.323 |
| rechallenge=positive | 31 | 1 | 0 | 0.969 | 1.000 | 0.984 | 0.889 |
| route | 0 | 0 | 34 | - | 0.000 | - | - |
| subject_age | 84 | 7 | 0 | 0.923 | 1.000 | 0.960 | 0.857 |
| subject_disorder=indication | 39 | 28 | 59 | 0.582 | 0.398 | 0.473 | 0.158 |
| subject_disorder=subject | 0 | 0 | 14 | - | 0.000 | - | - |
| subject_sex | 64 | 17 | 16 | 0.790 | 0.800 | 0.795 | 0.758 |
| temporal_sequence=compatible | 122 | 3 | 6 | 0.976 | 0.953 | 0.964 | 0.870 |
| time_to_onset | 10 | 4 | 12 | 0.714 | 0.455 | 0.556 | 0.278 |

### Naranjo item accuracy (test)

| tier | accuracy (dk = not reported) | recall on gold yes/no | precision of reported | correct | wrong | missed | spurious |
|---|---|---|---|---|---|---|---|
| real_naranjo | 0.849 | 0.796 | 0.974 | 74 | 2 | 17 | 0 |
| real_narrative_only | 0.333 | 0.097 | 0.818 | 9 | 2 | 82 | 0 |
| template | 0.948 | 0.855 | 0.994 | 471 | 1 | 79 | 2 |

### Category right / wrong / abstain (test)

| tier | n | gold answerable | right | wrong | abstain | selective acc. | coverage | gold abstain: correct abstain / false answer |
|---|---|---|---|---|---|---|---|---|
| real_naranjo | 18 | 17 | 11 | 0 | 6 | 1.000 | 0.647 | 1 / 0 |
| real_narrative_only | 18 | 17 | 0 | 0 | 17 | - | 0.000 | 1 / 0 |
| template | 157 | 100 | 79 | 5 | 16 | 0.940 | 0.840 | 56 / 1 |

### Risk-coverage (confidence = weakest admitted item span score)

**real_naranjo**: tau 0.0: coverage 0.61, risk 0.00; tau 0.3: coverage 0.61, risk 0.00; tau 0.5: coverage 0.61, risk 0.00; tau 0.6: coverage 0.61, risk 0.00; tau 0.7: coverage 0.61, risk 0.00; tau 0.8: coverage 0.61, risk 0.00; tau 0.9: coverage 0.61, risk 0.00; tau 0.95: coverage 0.28, risk 0.00; tau 0.99: coverage 0.11, risk 0.00

**real_narrative_only**: tau 0.0: coverage 0.00, risk -; tau 0.3: coverage 0.00, risk -; tau 0.5: coverage 0.00, risk -; tau 0.6: coverage 0.00, risk -; tau 0.7: coverage 0.00, risk -; tau 0.8: coverage 0.00, risk -; tau 0.9: coverage 0.00, risk -; tau 0.95: coverage 0.00, risk -; tau 0.99: coverage 0.00, risk -

**template**: tau 0.0: coverage 0.54, risk 0.07; tau 0.3: coverage 0.54, risk 0.07; tau 0.5: coverage 0.54, risk 0.07; tau 0.6: coverage 0.54, risk 0.07; tau 0.7: coverage 0.54, risk 0.07; tau 0.8: coverage 0.54, risk 0.07; tau 0.9: coverage 0.54, risk 0.07; tau 0.95: coverage 0.33, risk 0.08; tau 0.99: coverage 0.08, risk 0.08

### Failure modes (test)

**real_naranjo**: {"abstained:contradiction": 2, "abstained:key_fact_not_reported": 4}; abstain reasons {"contradiction": 2, "key_fact_not_reported": 5, "low_confidence": 0, "no_subject": 0}; gold abstain reasons {"None": 17, "key_fact_not_reported": 1}

**real_narrative_only**: {"abstained:key_fact_not_reported": 17}; abstain reasons {"contradiction": 0, "key_fact_not_reported": 18, "low_confidence": 0, "no_subject": 0}; gold abstain reasons {"None": 17, "key_fact_not_reported": 1}

**template**: {"abstained:key_fact_not_reported": 13, "abstained:no_subject": 3, "answered_but_gold_abstains:no_subject": 1, "wrong_category:missed_item": 5}; abstain reasons {"contradiction": 1, "key_fact_not_reported": 60, "low_confidence": 0, "no_subject": 11}; gold abstain reasons {"None": 100, "contradiction": 4, "key_fact_not_reported": 52, "no_subject": 1}

### Citation validity (extractor candidates, before the gate)

* phee: 3700/3700 = 1.0000; gate rejections: 0
* real_naranjo: 3080/3080 = 1.0000; gate rejections: 0
* real_narrative_only: 2646/2646 = 1.0000; gate rejections: 0
* template: 2158/2158 = 1.0000; gate rejections: 0

### Replay (inference)

{"phee": {"identical": true, "n": 300}, "real_naranjo": {"identical": true, "n": 18}, "template": {"identical": true, "n": 157}}

### Replay (training: full run vs a separate 150-step replay run)

weights equal: True; batch stream equal: True; code equal: True; 4c16c7ade1c587fca6edb587206a4c53c86620acd9e96f5739512657375f914a vs 4c16c7ade1c587fca6edb587206a4c53c86620acd9e96f5739512657375f914a

### Negative controls

all as expected: True; 95 controls; baseline VERIFIED

| control | verdict | failing checks |
|---|---|---|
| abstention_removed | REJECTED | f.contradiction, g.decision, h.replay |
| answer_turned_into_abstention | REJECTED | g.decision, h.replay |
| candidate_score_changed_replay | REJECTED | g.decision, h.replay |
| category_flipped | REJECTED | g.decision, h.replay |
| cli_full_anchors_plain_verified | VERIFIED | - |
| cli_json_stdout_is_one_json_document | VERIFIED | - |
| cli_missing_train_meta_exit_4 | exit 4 | - |
| cli_thresholds_1e400_rejected | exit 1 | x.unreadable |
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
| forged_training_arch_without_anchor_exits_4 | UNPINNED_TRAINING | - |
| forged_unscored_candidate_inject | REJECTED | h.replay |
| full_anchors_plain_verified | VERIFIED | - |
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
| no_train_meta_exits_4 | UNPINNED_TRAINING | - |
| numerics_not_an_object | REJECTED | x.structure |
| numerics_value_non_ascii | REJECTED | x.structure |
| numerics_value_not_a_string | REJECTED | x.structure |
| numerics_value_not_printable | REJECTED | x.structure |
| numerics_value_too_long | REJECTED | x.structure |
| offsets_are_booleans | REJECTED | d.facts, e.gate, h.replay |
| overflow_float_1e400_rejected_at_read | REJECTED | x.unreadable |
| overflow_float_in_record_rejected_at_read | REJECTED | x.unreadable |
| overflow_negative_float_rejected_at_read | REJECTED | x.unreadable |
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
| thresholds_bool | REJECTED | h.thresholds |
| thresholds_both_bool | REJECTED | h.thresholds |
| thresholds_extra_key | REJECTED | h.thresholds |
| thresholds_infinite | REJECTED | h.thresholds |
| thresholds_string | REJECTED | h.thresholds |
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
| tpl-106-00206 | rechallenge | missing | 1 / 1 / True / True | 1 / 1 / True / True / 0 / 0 | True / 407 / 20 / 14 / 0/0 |
| tpl-106-00244 | alternative_causes | missing | 1 / 1 / True / True | 12 / 12 / True / True / 1 / 0 | True / 403 / 63 / 6 / 1/11 |
| tpl-106-00303 | objective_evidence | missing | 1 / 1 / True / True | 40 / 40 / True / True / 10 / 0 | True / 406 / 69 / 5 / 7/39 |
| tpl-106-00308 | dechallenge | missing | 1 / 1 / True / True | 1 / 1 / True / True / 0 / 0 | True / 404 / 77 / 6 / 0/0 |
| tpl-106-00385 | dechallenge | missing | 1 / 1 / True / True | 1 / 1 / True / True / 0 / 0 | True / 408 / 22 / 10 / 0/0 |
| tpl-106-00448 | alternative_causes | missing | 1 / 1 / True / True | 1 / 1 / True / True / 0 / 0 | True / 399 / 32 / 3 / 0/0 |
| real-PMC10993546 | alternative_causes | missing | 1 / 1 / True / True | 1 / 1 / True / True / 0 / 0 | True / 372 / 41 / 12 / 0/0 |
| real-PMC11162294 | rechallenge | missing | 1 / 1 / True / True | 1 / 1 / True / True / 0 / 0 | True / 387 / 28 / 11 / 0/0 |
| real-PMC11807995 | rechallenge | missing | 1 / 1 / True / True | 1 / 1 / True / True / 0 / 0 | True / 379 / 29 / 10 / 0/0 |
