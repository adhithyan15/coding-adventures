## [Unreleased] - Validate scoped relation fact names

A named vocabulary with relations checks the predicate of every `relate`
fact at compile time. The diagnostic catches misspellings within a rulebook
and in rulebooks inheriting their vocabulary from the program.
