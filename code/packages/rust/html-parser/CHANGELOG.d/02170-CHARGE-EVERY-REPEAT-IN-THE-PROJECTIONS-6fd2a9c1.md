### Security

- Route every read of element text in the browser projections through the
  projection budget, option lists included. Only the first read of an element's
  own text is free.
- Charge the attribute values that other records repeat: a control's id, name
  and type in its labels, an `optgroup` label in its options, a property value
  under each further `itemprop` name, and a form's submitter ids in each
  validation record. Count form attribute names, which event-handler lists
  repeat, with their values.
- Add a property test that nests every element around one large string and
  checks the string bytes of every projection against a multiple of the page.

### Changed

- As in the HTML standard, only a direct `summary`, `legend` or `caption` child
  describes its `details`, `fieldset` or `table`.
- A `select` no longer lists the options of a `select` nested inside it.
