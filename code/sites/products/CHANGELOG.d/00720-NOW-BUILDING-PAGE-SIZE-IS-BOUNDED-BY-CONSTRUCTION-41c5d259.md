- `/factory/now-building/` now has a byte bound by construction instead of
  count caps alone. New `now-building-budget.ts` holds the limits:
  the 10 most active product lines are shown (a single line counts the rest),
  the 8 newest changes in each, at most 3 product and 3 spec links per change
  ("+N more"), commit subjects, backlog text and PR titles clipped to 120 code
  points (the linked PR or backlog file holds the full text), and labels to 40.
  Each list row is measured in UTF-8 bytes and falls back to a bare form over
  1 KiB; each list then takes rows newest first until its budget (20 KiB merged,
  5 KiB in progress, 7 KiB open PRs) is spent, so the oldest rows drop first.
  The document is proved to stay under `NOW_BUILDING_MAX_BYTES` (44 KiB) by
  `now-building-size.test.ts`, which renders the real page shell and CSS from
  hostile input (400-character `&` titles, 2^53 - 1 PR numbers, 30 products and
  IDs per change, hundreds of rows). With the 2026-12-13 feed the page went from
  63.8 KB to 38.5 KB; one change naming 26 specs had cost 3.5 KB on its own.
  `activity.ts` now accepts only safe integers and at most 9 fractional-second
  digits in timestamps, which bounds how wide a number or time can print.
