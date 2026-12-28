## Unreleased — build conduit's native addon explicitly (#24114)

- `BUILD` and `BUILD_windows` now build and copy `conduit`'s `.node` addon
  with the same commands as `conduit`'s own BUILD, and declare
  `needs-toolchain: rust`. Before, a clean checkout failed unless
  `conduit`'s BUILD had already run in the same workspace.
