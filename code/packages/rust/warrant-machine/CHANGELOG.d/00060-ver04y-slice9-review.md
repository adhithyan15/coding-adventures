### Changed (VER04y slice 9 review, #21625)

- `DischargeLimits` has `machine: MachineLimits` (`load::with_document_limits`), so `steps` 5 to 8
  can be discharged when `machine.max_steps` and `hw.max_refine_k` are both raised. The defaults
  are unchanged.
- `discharge_document_handing` passes each certificate through a hook, for the flipped-literal
  test: W0821 end to end.
- Rows for chains of 61, 62 and 63 models as they behave today (#24246), for raised limits, and
  for the flipped literal.
