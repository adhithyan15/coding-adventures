### Changed (VER04y slice 6b review)

- The only public entry is `discharge_document` (and `discharge_document_with`): the digest the
  rows name is computed from the bytes that are parsed.
- Each sabotage candidate is offered only to the rows it can affect and keeps a stable id;
  `ClaimReport::controls` names the one that fired for each row.
- The checker's wire map is compared with the lowering of `abs` (W0821 on a difference).
- A `boundary` or `inv` conjunct that is true everywhere, and an `init` row with nothing to
  check, are W0820. A receipt is written only when every claim is `checked`.
- One model may be both the `boundary` and the `inv`. A conjunct that cannot be lowered inside
  the driver is an error.
- The host store no longer uses the process id, checks that the file it opened is the file it
  examined, and `required_capabilities.json` names narrower targets.
