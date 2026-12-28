### Security

- Charge head-element base URL resolution to the projection budget: the base is
  accepted or refused before any head link is resolved, and `imagesrcset`
  candidates are counted one by one. The base target is counted for every
  element, since any element can be a command element.
- Report `projection-copy-limit` for refusals made by the form descriptors,
  which ran after the diagnostics were collected.
