---
category: Repo policy / workflow reminders
---

# Capping a generated page's lists by item count does not bound its bytes

`/factory/now-building/` is generated from 14 days of main and the live open-PR
list. Its lists were capped by count (8 changes per product line, 25 backlog
rows, 30 open PRs), so it looked bounded, but each row's size was not: one
merged change named 26 spec files and 9 products and rendered as a 3.5 KB row.
The page-weight ceiling in `code/sites/blog/products-quality-targets.ts` was
raised from 48 to 64 KiB, then 80 KiB was proposed, and every overflow failed
whichever unrelated PR next rebuilt the products site.

The fix bounds the page by construction (`code/sites/products/now-building-budget.ts`):
cap the per-row lists too, clip free text by code point, measure each rendered
row in UTF-8 bytes with a bare fallback, and give each list a byte budget that
admits rows newest first. A test renders the real page from hostile input
(maximum-length titles of `&`, the widest escape at 5 bytes; the largest
accepted integers; hundreds of rows) and asserts the bound; the gate ceiling is
then the bound plus headers, checked by a test so the two cannot drift.

### What to do differently

- For any page generated from growing input, ask what bounds the *bytes*, not
  the item count. Nested lists inside a row (links, tags, IDs) and free text
  are the usual leaks.
- Validators that accept "any non-negative integer" or "any fractional seconds"
  leave the printed width unbounded; accept safe integers and fixed widths.
- Do not raise a page-weight ceiling to absorb data growth. Raise it only for a
  reviewed change in the page's design, and derive it from a proved bound.
