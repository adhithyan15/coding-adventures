## 0.1.0: names, third review

- A name may end in a ZWNJ or ZWJ.
- A combining mark no longer separates two blank letters.
- Names refuse U+FFFC, space at either end and two spaces in a row, and U+1D159
  counts as a blank letter.
- A blank letter cannot start or end a name.
- `cargo check` reports an invalid authored literal.
- `rename` refuses a container or decorative image with `TreeError::NoName`.
- `BUILD` runs the capability analyzer before the tests.
