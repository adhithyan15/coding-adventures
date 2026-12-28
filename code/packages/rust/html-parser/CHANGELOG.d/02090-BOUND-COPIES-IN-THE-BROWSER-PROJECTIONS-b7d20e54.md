### Security

- Bound option copies and other per-reference copies in the browser content
  tree, render tree and document projections (CWE-400, CWE-407, CWE-776), and
  look referenced elements up in indexes built once.

### Changed

- `datalist_options` and `BrowserFormDatalist::options` are now shared slices
  (`Arc<[_]>`).
- `BrowserContentTree`, `BrowserRenderTree` and `BrowserDocument` carry
  `diagnostics`, which records `projection-copy-limit` when text past the copy
  budget was left out.
- `form=` and `popovertarget=` name the first element with the id, as
  `getElementById` does, so elements that repeat an id no longer each receive
  the same controls or invokers.
