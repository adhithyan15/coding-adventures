/**
 * now-building-page.ts — the full "Now building" feed at `/factory/now-building/`.
 *
 * /factory/ shows three changes per product line so the front page stays small
 * (Lighthouse's simulated network makes every kilobyte of document cost first
 * paint, and the page scored exactly the 0.95 gate with the full list).  The
 * complete form of the same generated section lives here.  This page is a
 * constant, not a `data/pages/*.page` file, on purpose: every authored data file
 * of the products site is enumerated in the build-tool source-input registry
 * (and mirrored into every language's build tool), and this page has no
 * authored content beyond two sentences.
 *
 * Its size is bounded by construction (now-building-budget.ts): the lists are
 * cut by count, text is clipped, and each list has a byte budget.
 */

import { parsePageModel, type PageModel } from "./page-model.ts";

export const NOW_BUILDING_ROUTE = "factory/now-building";

export const NOW_BUILDING_PAGE: PageModel = parsePageModel({
  route: NOW_BUILDING_ROUTE,
  title: "Now building: everything merged",
  description: "Everything merged to main in the last 14 days, grouped by product line, with the in-progress backlog rows and the open pull requests. Generated from git history.",
  lede: "The full list behind the Now building section of the factory page: the newest changes of the ten most active product lines (up to eight each), the in-progress backlog rows and the open-PR snapshot. The page has a fixed size, so the oldest rows are left out first and long titles are shortened; each row links to its pull request or backlog file. Generated from the repository's history; nothing here is written by hand.",
  sections: [{
    id: "now-building",
    title: "Now building",
    blocks: [
      { t: "p", text: "This is the complete form of the [factory page's](/factory/#now-building) summary. It is generated from the last 14 days of history on main, the product files and the backlog files, and refreshed by a daily deploy." },
      { t: "now-building", perGroup: null },
    ],
  }],
}, "now-building-page.ts");
