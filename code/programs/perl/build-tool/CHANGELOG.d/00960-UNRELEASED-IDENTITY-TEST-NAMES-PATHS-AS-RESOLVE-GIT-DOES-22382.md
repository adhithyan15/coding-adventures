## Unreleased - the per-path identity test passes on Windows (#22382)

- **Test fix, no change to the tool.** The test stubs the identity check to
  answer "inside" for one path. It named the program as `File::Spec->catfile`
  spells it (`\` on Windows), but `resolve_git` asks with the `abs_path`
  spelling (`/`), so the stub never matched and `build (windows-2025)` failed.
  The test now names both paths through `abs_path`.
