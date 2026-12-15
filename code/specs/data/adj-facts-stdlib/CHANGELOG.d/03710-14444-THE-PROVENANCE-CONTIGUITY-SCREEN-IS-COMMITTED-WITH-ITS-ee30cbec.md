- **#14444: the provenance contiguity screen is committed, with its guards and control arms.**
  `code/scripts/adj_stdlib_contiguity_screen.py` (tests: `code/scripts/tests/test_adj_stdlib_contiguity_screen.py`,
  spec: `ADJ-STDLIB-COVERAGE.md` section 9) screens every `source "..."` span against the page bytes pinned in
  the provenance CAS, offline and read-only. Unscreened spans are never counted as passing. It refuses to
  report on fewer than 200 libraries, and refuses unless its own control pairs differ (contiguous vs reordered;
  inline-tag split vs the tag-as-break `cirrus , ` artifact of #14752; NBSP tier; escaped-quote span; locator
  scoping). Run it: `python3 code/scripts/adj_stdlib_contiguity_screen.py`.

  First real run: 832 spans in 362 of 723 libraries, 339 distinct locators; 0 passing, 0 failing, 832
  `unscreened_no_bytes`, because none of the cited pages is pinned in the CAS (it pins 7 MathWorld/OpenStax
  bodies, none cited by a facts span). No `.adj` change. CI runs the unit tests only (the `contracts-adj-stdlib`
  gate now selects on the script and its test); the corpus run is deliberately not a gate because it would exit 4
  until pages are pinned. #14444 stays open until they are. Earlier changelog figures that came from the
  scratchpad instrument ("563 values examined, 60 non-contiguous ...") remain unreproduced by any commit.

  Fails closed (security review): exit 5 when the CAS rejects a pin (this was previously invisible: rejected pins
  never reached the report), exit 6 when below `--min-screened` or over `--max-unscreened-fraction` (default 0.5),
  exit 7 for a bad `--snapshot-map`; digests are validated as 64 hex before becoming paths; conflicting receipts
  are rejected; page text is memoized per locator; bodies over 16 MiB are unscreened; self-closing `<script/>`
  no longer drops the rest of a page.
