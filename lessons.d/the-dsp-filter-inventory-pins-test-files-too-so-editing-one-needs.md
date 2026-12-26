---
category: TypeScript / JavaScript
---

# The DSP filter inventory pins test files too, so editing one needs its pin updated in the same PR

PR #22765 edited `typescript/test-bootstrap/tests/fuzz.test.ts` (to stop a
missing fixture from passing), not a producer source. "Repo-wide metadata
contracts" failed with `source_drift`, because `dsp-filters-inventory-v1.json`
pins that test by git blob id as well as `src/fuzz.ts` and `src/pbt.ts`.

Do not guess which files are pinned from their role. Before pushing, commit and
run the check, whatever kind of file changed:

```
python3 code/scripts/validate_dsp_filter_assurance_inventory.py --repo-root . --self-test
```

To record a reviewed change, update the path's `reviewed_current_blob_oid` and
`reason` in both `EXPECTED_SOURCE_MIGRATIONS` and the inventory JSON, then set
the validator's own entry in the JSON to `git hash-object` of the edited
validator, all in one commit. Leave the historical and comparison-base blobs
alone.
