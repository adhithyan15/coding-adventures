## Unreleased - MAKE_FUNCTION, jumps and text caps

### Security

- Mini VM: `MAKE_FUNCTION` registered whatever was on the stack. It now takes
  only a code object from the running code's constants (CWE-913).
- Jump targets must be instructions of the same code (CWE-129).
- Text made from lists (`str`, `print`, `+`, dict keys, operators) stops at
  10,000,000 characters, and trace lines at 200, so shared sublists can no
  longer exhaust memory (CWE-770).
- `len()` refuses a function and `type()` calls it `"function"` (CWE-843).
