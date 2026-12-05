# Merge repository input registries as unions and run the coverage guard

When two branches add distinct package rows to a repository-input registry, a
conflict resolution can silently keep one row and drop the other. The consumer
coverage test catches this even when the affected package code is unchanged.

Resolve registry conflicts by retaining every applicable row, then run the
coverage guard and the focused consumer-selection tests before committing.

category: CI & GitHub Actions
