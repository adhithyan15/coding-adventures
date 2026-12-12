# Changelog

## Unreleased

- Add immutable sequence admission for durable mapping records, including exact
  duplicate recognition and typed conflict, older, and gap refusals.
- Keep record encoding validation ahead of sequence classification and preserve
  the original cursor on every refusal.
