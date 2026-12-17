/**
 * now-building-budget.ts — the size limits of the "Now building" feed (PF-019).
 *
 * This file has no imports on purpose: the blog package's web-quality targets
 * read `NOW_BUILDING_MAX_BYTES` from it to check that the page-weight ceiling
 * for /factory/now-building/ sits above the bound proved here, without pulling
 * in the products site's renderer.
 *
 * ## Why the page needs a bound by construction
 *
 * The full feed at /factory/now-building/ is generated from 14 days of main and
 * the live open-PR list, so its input grows with activity.  Capping the lists by
 * item count alone (8 changes per product line, 25 backlog rows, 30 open PRs)
 * did not bound the page: one merged change named 26 spec files and 9 products,
 * and that single row cost 3.5 KB.  The page-weight ceiling kept having to be
 * raised (48 -> 64 -> 80 KiB) and every overflow failed the
 * next pull request that rebuilt the products site.
 *
 * ## The three layers
 *
 *   1. Count caps.   At most `groups` product lines are shown (the most active
 *                    ones), `perGroup` newest changes in each, and per change at
 *                    most `productsPerItem` product links and `idsPerItem` spec
 *                    or backlog links ("+N more" says how many were left out).
 *   2. Text clips.   Every free-text field (commit subject, backlog row text,
 *                    PR title) is cut to `titleChars` code points, and every
 *                    short label (ID, status, bot name) to `labelChars`.  The
 *                    full text is one click away: each row links to its pull
 *                    request or backlog file.
 *   3. Byte budgets. Every list row is rendered and measured in UTF-8 bytes.
 *                    A row over `rowBytes` is replaced by its bare form (link,
 *                    clipped title, date).  Each list then takes rows newest
 *                    first until its byte budget is spent and counts the rest,
 *                    so a busy window drops its oldest rows first.
 *
 * Layer 3 alone gives the bound; layers 1 and 2 keep it from biting often, so
 * the page shows many short rows instead of a few huge ones.
 *
 * ## The arithmetic
 *
 *   rows     feedBytes + inProgressBytes + openPrsBytes   20 + 5 + 7 = 32 KiB
 *   chrome   the document head with the sliced CSS (~3.8 KB), site header
 *            and footer, title, lede, intro paragraphs, the stats list, the
 *            bot line, the "and N more" lines and at most `groups` group
 *            headings: fixed text and bounded numbers, ~11 KB     <= 13 KiB
 *   ──────────────────────────────────────────────────────────────────────
 *   bound    NOW_BUILDING_MAX_BYTES                                 45 KiB
 *
 * Measured on 2026-12-13: the hostile shapes in the test render at 30.4 KB
 * (many tiny rows), 41.5 KB (every field at its maximum) and 42.7 KB (rows just
 * under the row limit); the real page, from that day's feed, at 38.5 KB.
 *
 * Every number on the page is a validated safe integer (at most 2^53 - 1, so at
 * most 25 characters with separators), every timestamp is fixed width, and the
 * widest escape is `&` -> `&amp;` (5 bytes for one character; a UTF-8 code
 * point is at most 4).  So a bare row is at most about 800 bytes, under
 * `rowBytes`, and nothing on the page grows with the input except up to a
 * budget.  `now-building-size.test.ts` renders the page from hostile input that
 * maximises every field and checks it stays under `NOW_BUILDING_MAX_BYTES`.
 */

export const NOW_BUILDING_LIMITS = {
  /** Product lines shown on the page, the most active first in the cut. */
  groups: 10,
  /** Newest changes shown per product line. */
  perGroup: 8,
  /** Backlog rows considered for the In progress list. */
  inProgress: 25,
  /** Open pull requests considered for the open-PR list. */
  openPrs: 30,
  /** Product links per change. */
  productsPerItem: 3,
  /** Spec or backlog links per change. */
  idsPerItem: 3,
  /** Code points kept of a commit subject, backlog row text or PR title. */
  titleChars: 120,
  /** Code points kept of an ID, a status or a bot label. */
  labelChars: 40,
  /** A rendered row larger than this is replaced by its bare form. */
  rowBytes: 1024,
  /** Bytes of rows across all product-line groups. */
  feedBytes: 20 * 1024,
  /** Bytes of rows in the In progress list. */
  inProgressBytes: 5 * 1024,
  /** Bytes of rows in the open-PR list. */
  openPrsBytes: 7 * 1024,
  /**
   * The compact form shown on /factory/ (a `perGroup` cap).  The front page is
   * scored by Lighthouse on document bytes, and the full feed already has its
   * own page, so the front page shows a fixed-size taste of it: the
   * `compactGroups` most active lines, at most `perGroup` changes in each, in
   * at most `compactFeedBytes` of rows, plus `compactInProgress` backlog rows in
   * at most `compactInProgressBytes`.  Everything else is one link away.
   */
  /** "Applied later" PR links kept per lesson on a capped lesson list. */
  laterPrs: 3,
  compactGroups: 3,
  compactFeedBytes: 4 * 1024,
  compactInProgress: 3,
  compactInProgressBytes: 1536,
} as const;

/**
 * Upper bound, in bytes, of the compact "Now building" fragment on /factory/
 * (everything the block emits, for any input the feed parsers accept).  The
 * rows are byte-budgeted (4 + 1.5 KiB); the rest is fixed text, at most
 * `compactGroups` + 1 headings, the summary list and the closing link.
 */
export const NOW_BUILDING_COMPACT_MAX_BYTES = 9 * 1024;

/**
 * Upper bound, in bytes, of the /factory/now-building/ HTML document for any
 * input the feed parsers accept.  Proved by now-building-size.test.ts.
 */
export const NOW_BUILDING_MAX_BYTES = 45 * 1024;

/**
 * Upper bound, in bytes, of the /factory/ front-page document under hostile
 * activity input (the compact feed and capped lessons list at their widest).
 * Proved by now-building-size.test.ts.  The built page is about 54 KB; the
 * Lighthouse performance score tracks document bytes, so this is the headroom
 * the 0.97 gate relies on.
 */
export const FACTORY_MAX_BYTES = 60 * 1024;
