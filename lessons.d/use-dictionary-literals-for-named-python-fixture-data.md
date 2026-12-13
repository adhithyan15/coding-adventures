---
category: Python
---

# Use dictionary literals for named Python fixture data

The VER35h process-runner tests initially built named invocation fixtures with
`dict(environment={}, cwd="/", ...)`. Ruff's C408 rule rejected these calls.
Use dictionary literals for fixed named fixture data, then update the admitted
fields explicitly for mutation controls. Run the repository-pinned linter on
test helpers as well as production code before sending the security review.

The same check applies to a production assembler's temporary keyword argument
mapping. VER35bo repeated the C408 failure in both its assembler and test setup;
fix both literals before starting the actual isolated run, then rerun the full
lint command rather than assuming a passing unit test covers repository lint.
