- Each product page now stamps its own "As of" commit and date (PF01 section 9).
  Before, every page printed the 2026-11-30 seed snapshot, including the 34
  pages written or fully re-checked since. The optional `measuredAt` field
  holds the merge commit and date of the pull request that last checked the
  record; the commit links to GitHub. Records without it keep the seed stamp.
  Both validators check the shape and refuse a date before the seed snapshot,
  and a test refuses a record whose timeline cites work newer than its stamp.
