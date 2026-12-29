## Capture-free variants of the capturing built-ins

- `email_address_text`, `dot_atom_email_address_text`, `full_date_text`,
  `full_time_text`, `date_time_text`, `semantic_version_text`,
  `http_url_text` and `mime_type_text`: the same languages without captures,
  so that a list can be written (`SFX-CAP-002` forbids repeating a capture).
- Each pair is built from the same private snippets. `tests/capture_free.rs`
  checks equal lowered trees once captures are removed, and a differential
  against the capturing built-in and its oracle.
