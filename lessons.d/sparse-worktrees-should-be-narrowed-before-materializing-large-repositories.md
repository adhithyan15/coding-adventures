---
category: Repo policy / workflow reminders
---

# Sparse worktrees should be narrowed before materializing large repositories

A sparse checkout configured with a broad root pattern still materializes the
whole repository, even when a task only needs one Rust package and a few
documents. Repeating that mistake across isolated review worktrees consumes
disk needed by build artifacts and can interrupt other validation.

**Fix:** inspect the active sparse patterns and checkout size before creating a
review successor. Use `--no-checkout` or an existing isolated tree, set exact
package, dependency, instruction, spec, and lesson paths before populating it,
and confirm reclaimed space before starting builds.
