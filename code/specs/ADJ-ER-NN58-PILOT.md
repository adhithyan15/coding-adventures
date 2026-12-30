# ADJ synthetic ED intake pilot with NN58

## Scope

Compare conditional reader paging with four always-on readers on one synthetic emergency department intake note at a time. The router emits reader names. Each reader emits findings with original UTF-8 byte spans. The native Rust ADJ interpreter evaluates the research rules and returns proof citations. The study measures agreement with synthetic gold annotations and does not evaluate clinical decision quality.

## Evidence and replay

Each finding has one of ten field names, a normalized value and a half-open byte interval into the selected source. Serialize facts, the frozen rulebook and the queries as a standalone ADJ program. Keep the original UTF-8 source bytes, SHA-256 digests and exact span references beside the program. A saved program replays with the native interpreter and no model files. Sensitivity trials mark a hypothetical replacement as a separate source and leave the original program intact.

## Benchmark contract

Generate disjoint TRAIN, DEV and TEST wording catalogs of 48,000, 4,000 and 8,000 records. Fit byte n-gram statistics on TRAIN and use the pinned NN58 scalar interpreter for every affine gradient and optimizer update. Select routing and reader thresholds on DEV. Report expert calls, finding recall, exact value-and-span sets, and exact hypothesis, uncertainty and follow-up sets. Evaluate ADJ outputs against the frozen rules supplied with gold findings. Keep source-level citation checks separate from memoized comparisons of semantic label sets.

Validate proof behavior against the independent rule oracle. Report false and missed findings alongside successful demos. Freeze novel combinations and temporal controls before candidate scoring.
