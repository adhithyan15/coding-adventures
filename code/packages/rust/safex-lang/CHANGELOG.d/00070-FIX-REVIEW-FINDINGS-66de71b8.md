## Fix-review findings

- Two nested steps that run at most once (`optional optional "b"`) are warned
  about like their parenthesized form; `explain` called them clean.
- A report that lands exactly on its size limit no longer drops diagnostics
  without saying so.
- Only `safex 1` is accepted, not `safex 01`, wherever on the line it stands.
- Capture names that are cut to the same text are numbered.
