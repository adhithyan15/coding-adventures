## Added experimental raw literal CPU translation

- Preserve R0a syntax and original literal/raw-group spans while lowering to
  public candidate IR. Always compile through the independent checked VM.
- Make prefix-default AtStart, WholeText and Search explicit; offer Boolean
  and selected byte spans without an upstream runner or compatibility fallback.
- Admit node count and both sizing/emission work before IR allocation. Inject
  source, translation and VM limits; keep refusals distinct from no-match.
- Add independent literal models, source-span IR fixtures, UTF-8/NUL inputs,
  typed core budget checks and owned wrong-stage controls. Synthetic evidence
  does not establish official Rosie conformance or performance.
