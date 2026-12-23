## Every split of a hand-written list is judged

- A list written out by hand could split two ways and compile (CWE-436,
  CWE-20): with a terminator after it or a separator before it, when the
  separator had more than one step; with a second item written out; and when
  an optional part of the separator was read only as part of the item. Now
  both directions are judged, whole copies of the repeated body are taken off
  a side first, and where something still stands beyond the shared run every
  shorter run is judged too (SAFEX20 §7.5).
- This refuses more lists that split one way. With a terminator or a leading
  separator, 24% to 30% of the brute force's random lists that split one way
  are refused. The diagnostic says when it is another reading of the
  list that splits, and names the item and separator of the likelier one.
- The path form `any number of ("/", segment)` is now named among the shapes
  not read as a list.
- The brute-force law covers terminators, leading separators, separators of
  several steps with optional parts, and second copies, with a ceiling on
  over-refusal for each form.
