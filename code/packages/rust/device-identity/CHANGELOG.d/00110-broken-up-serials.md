### Security

- The serial shape is judged on letters and digits alone, so a serial broken up
  by spaces, punctuation, combining marks, variation selectors or zero-width
  characters is withheld. Command sets are judged one command at a time.
- `admit_name` treats a length header whose first byte is 0x20 or more as a
  header, not only as text, and a last pair behind a wrong length as cut.

### Removed

- A second serial-key reading of the bytes behind the header and a NUL trim,
  both already covered.
