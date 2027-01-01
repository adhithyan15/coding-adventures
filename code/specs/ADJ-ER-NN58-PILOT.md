# ADJ synthetic ED intake pilot with NN58

## Scope

Compare conditional reader paging with four always-on readers on one synthetic emergency department intake note at a time. The router emits reader names. Each reader emits findings with original UTF-8 byte spans. The native Rust ADJ interpreter evaluates the research rules and returns proof citations. The study measures agreement with synthetic gold annotations and does not evaluate clinical decision quality.

## Evidence and replay

Each finding has one of ten field names, a normalized value and a half-open byte interval into the selected source. Serialize facts, the frozen rulebook and the queries as a standalone ADJ program. Keep the original UTF-8 source bytes, SHA-256 digests and exact span references beside the program. A saved program replays with the native interpreter and no model files. Sensitivity trials mark a hypothetical replacement as a separate source and leave the original program intact.

## Benchmark contract

Generate disjoint TRAIN, DEV and TEST wording catalogs of 48,000, 4,000 and 8,000 records. Fit byte n-gram statistics on TRAIN and use the pinned NN58 scalar interpreter for every affine gradient and optimizer update. Select routing and reader thresholds on DEV. Report expert calls, finding recall, exact value-and-span sets, and exact hypothesis, uncertainty and follow-up sets. Evaluate ADJ outputs against the frozen rules supplied with gold findings. Keep source-level citation checks separate from memoized comparisons of semantic label sets.

Validate proof behavior against the independent rule oracle. Report false and missed findings alongside successful demos. Freeze novel combinations and temporal controls before candidate scoring.

## Affine score trace

`adj_er_research.affine_trace.trace_head(raw, head, span=...)` explains one
caller-selected, exported router or expert head over one byte fragment. The
caller supplies the complete raw byte buffer and an optional half-open byte
interval. The default interval covers the buffer. The function reports the
score and the score minus the head's threshold. Scoring and paging continue
through the existing pool entry points. The trace uses in-memory values and
leaves both pool and feature cache state untouched.

The pilot takes ASCII lowercase bytes, trims and collapses runs of ASCII
whitespace, replaces each maximal run of ASCII digits with `#`, and adds one
artificial space to each end. Binary features are the distinct windows of two,
three, four or five bytes, identified by lowercase hexadecimal. The trace lists
one additive term for each active feature, including those with a zero
coefficient, in hexadecimal order. Every occurrence has a normalized byte
interval and a raw interval covering its contributing input bytes, relative to
the full buffer. A digit marker and a collapsed interior space cover their
whole original runs. A byte window can start or end within a UTF-8 code point.
Occurrences identify artificial left and right padding explicitly. A window
made solely of padding has a null raw interval.

The report retains the distinct-feature normalizer `sqrt(max(gram_count, 1))`,
the normalized probe, affine weight, bias, threshold, and each gram's coefficient
and weighted contribution. For exact floating-point reconstruction,
`reconstruct_score(trace)` first sums the original coefficients with `math.fsum`,
then divides by the normalizer, multiplies by the affine weight, and adds the
bias in the pool's arithmetic order. Subtract the threshold after reconstructing
the score to obtain the margin. Summing individually rounded displayed
contributions may differ in the last bits. Multiple occurrences of a gram
provide locations for the same binary feature and contribute a single term.

For a target vector, trace each selected head on the same interval. Compute the
projected margin with `math.fsum` of target coefficient times reconstructed
head margin, retaining the per-head threshold subtraction. The weighted sum of
head contributions with the same gram key gives its projected additive term.
For a two-head contrast, the coefficients are `+1` and `-1`. Computing the exact
margin at head boundaries preserves the stored coefficients and the floating-
point operation order through a contrast.
