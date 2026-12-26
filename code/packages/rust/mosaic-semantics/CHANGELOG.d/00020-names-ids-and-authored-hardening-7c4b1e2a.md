## 0.1.0: names, ids and authored text, tightened

- `rename` also raises the generation of everything that then reads
  differently, and returns `Renamed` with the old and new ids.
- An element whose label is gone offers no actions in the agent view.
- Names refuse every format character except ZWNJ and ZWJ, and those only
  after a visible character, so a word may end in one.
- `authored_name!`, `authored_text!` and `authored_number!` pass their value
  as an associated constant, so no run-time value can be labelled authored.
- `insert` and `replace` take the sealed `IntoNode`. `Node` is not `Clone` and
  a `Structure` does not convert into one.
- A test compares the mark table with `unicode-normalize`, a new
  dev-dependency.
- Names refuse the unassigned default-ignorables and a few other characters
  that draw nothing, leading marks, more than eight marks in a row, extra or
  detached variation selectors, and runs of blank letters.
- Names refuse private-use characters.
