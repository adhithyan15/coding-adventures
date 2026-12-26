## Unreleased: the engram-electron wrapper is deleted

### Removed

- `code/programs/typescript/engram-electron`, the thin Electron wrapper around
  this web app, is deleted (UI93 slice 9, decision D5). It was never released,
  and it carried an Electron dependency tree that had to be patched. This
  package stays and is web only. The released desktop apps come from
  `code/programs/mosaic/engram-app`. The wrapper remains retrievable from git
  history.
