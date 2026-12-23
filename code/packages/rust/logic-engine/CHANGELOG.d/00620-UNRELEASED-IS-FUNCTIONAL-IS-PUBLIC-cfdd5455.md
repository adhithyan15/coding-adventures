## [Unreleased] - is_functional is public

- `KnowledgeBase::is_functional` is public, so `adj-verify` can skip the
  precedence search for predicates that cannot have rival answers.
- `enumerate_governing` works out the context order once per call instead of
  once per comparison, and resolves each conflict group once. A group of n
  answers with contexts cost on the order of n-cubed rebuilds of the order; it
  now costs n-squared lookups. Verdicts are unchanged.


