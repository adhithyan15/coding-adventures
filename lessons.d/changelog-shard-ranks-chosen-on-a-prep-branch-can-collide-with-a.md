---
category: Repo policy / workflow reminders
---

# Changelog shard ranks chosen on a prep branch can collide with a PR that merges first

The Flutter ENV4 change (UI48 §7.8) was prepared on a local branch while the
XAML platform library (#16302) was still in CI. Both added a
`mosaic-app-bindings/CHANGELOG.d/` shard. The prep branch checked that its
rank, 00280, was free **on main at the time**. #16302 merged first with 00280
and 00290, and cherry-picking the prep commits onto the new main produced two
`00280-…` shards. The files have different names, so git reported no
conflict, and nothing failed. The duplicate only showed up because the
changelog directory was listed before pushing.

**Now:** this is harmless. By owner decision on #24243, shards may share a
rank; ties are ordered by full filename, so the render is the same on every
machine, and CI-S20 R2 only warns.

**Do instead:** nothing is required. Choosing a fresh rank is a courtesy that
keeps the order of entries meaningful. Do not rename a shard only to clear the
warning, and never in an append-only changelog directory, where the rename is
rejected as a deletion.
