- Expanded the typed tokenizer-context surface and html5lib smoke importer to
  include resumable RCDATA/RAWTEXT/script end-tag-open states, giving parser and
  conformance callers standard labels for end-tag handoff points that do not
  require pre-seeded current-token internals.
