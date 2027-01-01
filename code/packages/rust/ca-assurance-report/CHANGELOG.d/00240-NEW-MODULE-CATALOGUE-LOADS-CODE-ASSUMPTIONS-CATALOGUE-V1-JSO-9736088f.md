- New module `catalogue`: loads `code/assumptions/catalogue-v1.json`,
  `evidence-kinds.json` and `non-claims.json`, found by walking up from the package
  directory. Fails closed on a missing, oversized (1 MiB / 256 KiB / 64 KiB, checked
  while reading), non-UTF-8 or malformed file: unknown or missing fields, duplicate
  keys, out-of-vocabulary values, dangling or cyclic `depends_on`/`refines`,
  inconsistent `refines`/`refined_by`, the catalogue-side AC-3/AC-8/AC-11/AC-15
  shape rules, evidence kinds named but not defined (or defined but unused), and
  evidence-id patterns that overlap or leave their manifest's namespace.
