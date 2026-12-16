---
category: Python
---

# Screens that require a causality-tool result in the same sentence as its name lose cases, and fetchers must catch http.client exceptions

### What went wrong (ADJ106 phase 0b)

The deterministic screen kept a paper only if one sentence contained both the tool name ("Naranjo") and its result ("score of 6"). Authors routinely write "The Naranjo scale was applied." and give the number in the next sentence or paragraph, so about 40 genuine case reports were silently dropped until a late recall check on the screen-rejected stages exposed them. Separately, the Europe PMC fetcher died mid-run on an uncaught `http.client.IncompleteRead`, which is not an `OSError` subclass in the cases the retry loop expected, and in-memory results were lost.

### Fix

- Screen with a same-paragraph (and following-sentence) result pattern, and keep named reject stages (`naranjo_mentioned_without_result_in_same_paragraph`) so recall can be audited by eye.
- In network code catch `http.client.HTTPException` and `OSError` together, and persist progress (hashes, cached files) after every item.

