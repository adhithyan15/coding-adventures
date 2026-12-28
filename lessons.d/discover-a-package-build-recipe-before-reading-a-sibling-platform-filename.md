---
category: BUILD files & dependency management
---

# Discover a package build recipe before reading a sibling platform filename

During read-only planning for a capability generator, an inspection requested
forme-capability/BUILD_windows because another TypeScript package had that
filename. The first BUILD read succeeded, then the missing Windows file stopped
the inspection before its remaining config reads. No build or implementation
ran, and no platform result was established.

Use rg --files within the actual package and read only returned paths. Build
recipes and test configs differ between packages; a neighboring package is a
format example, not proof that every platform/config file exists. Keep each
optional read guarded when collecting inventory so one absent path does not
silently hide the other results.

The same rule applies to search roots: an assumed `warrant*` program glob was
passed to rg and did not match any directory, producing an error instead of a
complete search. Discover existing directories first, then search those exact
paths; a wildcard spelling is not proof that the intended component exists.
A guessed portfolio registry filename later caused the same partial-search
error. Deriving a registry filename from its script name is not discovery;
list or existence-check that file before including it in a batched search.
