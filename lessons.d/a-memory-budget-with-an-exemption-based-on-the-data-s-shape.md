---
category: Rust
---

# A memory budget with an exemption based on the data's shape leaks; charge at the one place text is read and test the outputs as a whole

The HTML browser projections charged repeated text per path, and exempted any
element with no element children because "no other element holds it". Searches
for a descendant broke that premise: each enclosing element read the same leaf
for free. Attributes repeated by other records were also outside every charge,
and one test per known path could not find the unknown ones.

The fix was to key the free read on what has already been read, not on its
shape, and to add a property test that reads every string out of every output
(through `Debug`, so new fields are counted) for pages generated from every
element name. Run such a test with the constant budget set to zero: at its real
size the budget hides growth on any page small enough to test.
