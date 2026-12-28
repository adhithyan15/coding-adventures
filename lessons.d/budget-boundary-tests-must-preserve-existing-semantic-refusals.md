---
category: Testing & coverage
---

# Budget boundary tests must preserve existing semantic refusals

A class-item boundary test assumed the ECMAScript empty positive class would
compile when its written-item allowance was zero. This front end intentionally
refuses empty positive classes with `EmptyClass`, as its construct suite already
documents. The boundary test should assert that same semantic refusal rather
than unwrap success; it still proves the closing delimiter does not exhaust
`max_class_items`. Keep the separate negated-empty-class acceptance check.
