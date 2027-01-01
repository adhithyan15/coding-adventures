---
category: TypeScript / JavaScript
---

# A local package version bump can make a dependent npm install seek an unpublished registry version

### What went wrong

The TypeScript DisjointSet iterator was first prepared with a minor version bump
from `0.1.0` to `0.2.0`. Its own BUILD, tests, and packed consumer passed. The
Graph dependent package still declares `@coding-adventures/disjoint-set` at
`0.1.0`, while its lockfile resolves the local `../disjoint-set` package.
Against the bumped local package, Graph `npm ci` tried to fetch the unpublished
`0.1.0` release from the registry and failed with E404. A package-only gate did
not reveal that dependency resolution change.

### What to do

- Before changing an unpublished local package version, inspect direct
  dependents' manifest and lockfile specs, then run their exact clean BUILD
  scripts. This is a package-manager behavior check, not just a text check.
- Keep an additive feature under the existing version and an Unreleased
  changelog shard when its release version is not coordinated with dependent
  packages. For this iterator, restoring DisjointSet `0.1.0` made the Graph
  clean install and coverage BUILD pass without editing Graph's package files.
- When a coordinated version release is intended, update dependent manifests
  and lockfiles in a separate bounded item and verify packed external consumers
  as well as local builds before queueing.
