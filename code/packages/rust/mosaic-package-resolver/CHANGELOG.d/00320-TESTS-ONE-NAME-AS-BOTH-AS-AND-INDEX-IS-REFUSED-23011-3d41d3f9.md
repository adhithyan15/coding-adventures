### Tests — one name as both `as:` and `index:` is refused at callee load (#23011)

The analyzer now refuses it (`(row, row) => …` is not JavaScript), so the
test that pinned its hygiene rename now asserts the refusal.
