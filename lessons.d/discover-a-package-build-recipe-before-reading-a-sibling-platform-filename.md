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
