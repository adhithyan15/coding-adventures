## Lists written out by hand are judged too

- `X, any number of (S, X)` and `any number of (X, S), X` are the same list as
  `X, repeated, separated by S`, and are now refused with `SFX-AMBIG-004` when
  they split two ways (CWE-436, CWE-20). Before, writing a list out was
  accepted with no warning. The shape is found in the lowered IR, after
  snippets are expanded; SAFEX20 §7.5 and the README list what is still not
  read as a list.
- A split found in one round of a repetition that holds a position test is
  said to be one that **may** be there.
- A witness that needs characters around the list shows them, and line breaks
  are used only where nothing else will do.
- The test of the language rules' speed meters allocation instead of the
  clock.
