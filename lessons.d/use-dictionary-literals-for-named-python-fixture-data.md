---
category: Python
---

# Use dictionary literals for named Python fixture data

The VER35h process-runner tests initially built named invocation fixtures with
`dict(environment={}, cwd="/", ...)`. Ruff's C408 rule rejected these calls.
Use dictionary literals for fixed named fixture data, then update the admitted
fields explicitly for mutation controls. Run the repository-pinned linter on
test helpers as well as production code before sending the security review.
