---
category: BUILD files & dependency management
---

# A shared build input can select multiple package homes

`warrant_negctl.py` was originally tested as an input with exactly one consumer:
`rust/warrant-grammar`. The CRC Warrant oracle later imported its process
supervisor, and its repository input registry correctly added `python/warrant-oracle`.
The full build-tool suite then failed because two grammar-selection test stubs
omitted that newly registered package and still asserted that the helper could
select only grammar.

When an existing external input gains another consumer, update the discovered
package stubs and expected consumer maps in every overlapping selector test.
Keep the test-only helper path separate when it has only one home, and assert
that a shared helper selects exactly its complete consumer set, including the
appropriate per-language filters. Do not preserve a historical “only consumer”
expectation after adding a real consumer.
