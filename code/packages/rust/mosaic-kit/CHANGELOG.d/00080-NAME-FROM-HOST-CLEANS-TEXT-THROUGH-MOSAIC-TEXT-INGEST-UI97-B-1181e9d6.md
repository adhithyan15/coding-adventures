### `name_from_host` cleans text through `mosaic-text-ingest` (UI97 brick 6)

- A zero-width space now becomes a space. Before, it was removed, which joined
  the words on either side.
- A removed character standing between two characters that are neither ASCII
  nor white space now refuses the string, since they could combine
  (issue #23967, part 1).
- When a string has both a refused character and too much text, the refused
  character is reported.
- Cleaning allocates at most the 1024-byte name limit, not the input's length.
