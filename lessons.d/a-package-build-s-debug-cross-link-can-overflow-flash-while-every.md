---
category: BUILD files & dependency management
---

# A package BUILD's debug cross-link can overflow flash while every release image fits; run each BUILD line, not the release equivalents

`board-vm-uno-r4-firmware/BUILD` linked the UART server twice, once in the
dev profile and once with `--release`. Inlining changes in `board-vm-runtime`
made the dev image overflow the 240 KiB of flash by up to 47 KB. Every later
round of work rebuilt the release images only, so the branch carried a `BUILD`
that would fail in CI for many commits without anyone seeing it.

The fix was to drop the dev link, which proved nothing the release link does
not. Before reporting a firmware branch as good, run the lines of its `BUILD`
as written; and after changing inlining or code size in a crate a firmware
image links, build that image in every profile some `BUILD` uses.

Comparing old commits from `git archive` copies needs `tar -m` and a target
directory per copy: the archive's old timestamps otherwise make cargo reuse
another tree's artifacts.
