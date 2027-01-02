# SAFEX35: Stream the original direct-literal trie price

## Scope

Original validation currently materializes the direct literal words and all
other arms of every choice, then reads the word vector only to compute its
length and total UTF-8 bytes. These temporary vectors are unnecessary for this
price. Actual trie construction and lowering still need their own partitions.

This independent CPU compiler change replaces only the original-validation
pricing partition with a borrowed stream of direct literal texts. It does not
extend sharing, follow singleton sequences, alter matching or change a backend.
No measured speed improvement is asserted by the removal of these allocations.

## Contract

The private pricing function accepts a literal iterator and counts words and
UTF-8 bytes with checked arithmetic. Fewer than two words cost zero because the
original partition could not share them. Otherwise retain the existing price:
`bytes + words * (1 + bit_length(words))`. Count duplicate and empty literals
exactly as the existing direct partition does. Do not deduplicate or count
Unicode scalars instead of UTF-8 bytes.

The caller examines only each immediate arm's original node kind. Captures,
sequences and other opaque arms contribute no word, even when their children
are literals. The existing whole-tree/index validation precedes these indexed
reads. Malformed trees must still fail in their original validation phase.

Every original node, depth, work, instruction, memory, ambiguity and allocation
admission remains in its original order. Keep conservative trie fees, including
duplicate words, even when the eventual emitted trie is smaller. Arithmetic
failure retains the same CompileLimit diagnostic. No limits, capabilities,
runtime receipts, Usage fields or public APIs change.

## Evidence before release

Commit tests before implementation. Compare the streaming price to an
independent retained partition-and-price model on finite word lists containing
duplicates, empty texts, NUL, shared prefixes and multibyte Unicode. Include
owned wrong-deduplication, wrong-empty-filtering and scalar-count controls;
they must disagree on witnesses. Cover checked arithmetic at the count/byte
boundary without allocating gigantic strings.

Add focused mixed-arm validation and compile-budget edge checks where the
existing unit interfaces support them. Run the complete affected VM BUILD,
format, lint, coverage and required repository policies on the exact source.
Review source and evidence independently before Ready. Any later timing uses a
new source-bound protocol and retains controls and all samples; it does not
reuse a different feature's qualification or performance result.
