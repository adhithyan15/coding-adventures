### Unreleased — verified declared outputs in CAS

- Add KILN08's optional native `--export-dir` transport. Retain the original
  bounded build-output bytes through mandatory testing, quiescence and cleanup;
  deliver fixed ordinal files after the publication decision and before the
  unchanged v1 receipt. No-export behavior remains unchanged.
- Keep transport host access in an explicitly selected native adapter. The
  portable output consumer accepts only logical names, an injected byte source,
  hash provider and CAS interface; it supports empty products and file-like
  consumers without selecting native storage.
- Have the declared-package application admit exact native receipt/export sets,
  store actual output bytes in the existing CAS02 brick and verify independent
  readback before a `kiln-pilot-products/2` record. Publish `products.json` with
  an exclusive atomic no-replace commit; partial transport or unreferenced CAS
  data is not a finalized result. Graph association remains host provenance.
- Include the owned CI helper source glob in stage provenance, bind CAS before
  importing the output consumer, and extend hosted controls to recover actual
  CAS bytes and reject failed-test product publication. This adds availability,
  not output restore, cache hits, consumer cutoffs or crash durability.
