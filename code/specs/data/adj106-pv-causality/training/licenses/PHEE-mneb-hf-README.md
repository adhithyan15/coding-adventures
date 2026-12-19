---
pretty_name: PHEE
license: mit
language:
- en
dataset_info:
- config_name: default
  features:
  - name: input
    dtype: string
  - name: output
    dtype: json
  - name: schema
    dtype: json
configs:
- config_name: default
  data_files:
  - split: train
    path: data/train.jsonl
  - split: validation
    path: data/validation.jsonl
  - split: test
    path: data/test.jsonl
---

# PHEE

PHEE (event extraction), rebuilt for MNEB from the original release with character-level offsets.

**Source:** https://github.com/ZhaoyueSun/PHEE (`data/json`)

| config | split | records |
| --- | --- | --- |
| default | train | 2898 |
| default | validation | 961 |
| default | test | 968 |

## Labels

**events:** `adverse event`, `potential therapeutic event`

## Format

Each record has `input` (the text), `output` (gold annotations grouped by label) and `schema` (the label set with descriptions). Offsets are character offsets into `input`, half-open `[start, end)`.

```
"output": {
  "entities":  {"<label>": [{"text", "start", "end"}]},
  "relations": {"<label>": [{"head": {"text", "start", "end"},
                             "tail": {"text", "start", "end"}}]},
  "events":    {"<label>": [{"trigger": {"text", "start", "end"},
                             "arguments": [{"role", "text", "start", "end"}]}]}
}
```

Each schema item has a `description` and a `description_source`: `official` when adapted from the dataset's paper or guideline, `mneb` when written for MNEB. Relation datasets also give `setting` (`end_to_end` or `gold_entity`) and `negative_label`; relation items give `symmetric`. Event items list the `roles` valid for that event type.

Within a record, identical annotations are kept once and outer whitespace is trimmed from spans; source annotations are otherwise kept as annotated.

## Notes

- All events of a sentence are kept; the previous version kept only the first.
- Sub-arguments are flattened to `Main.Sub` roles; Severity, Speculated, Negated and Combination annotations are not included.
- Descriptions are adapted from Appendix A of the paper.

## Build

Built by `scripts/datasets/phee.py` in the MNEB repository.

## Citation

Sun et al. (2022), PHEE: A Dataset for Pharmacovigilance Event Extraction from Text. EMNLP.

License: mit
