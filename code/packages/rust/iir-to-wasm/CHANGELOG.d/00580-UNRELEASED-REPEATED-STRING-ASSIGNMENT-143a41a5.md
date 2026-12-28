## Unreleased — repeated string assignment

String variables written more than once use runtime handles even within one
basic block, so a later literal cannot replace an earlier read. Single-write
literals retain their folding path.

