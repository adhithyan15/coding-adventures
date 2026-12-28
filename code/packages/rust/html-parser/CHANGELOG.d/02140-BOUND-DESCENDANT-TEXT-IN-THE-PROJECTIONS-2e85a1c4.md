### Security

- Bound the descendant text that projection records repeat at each level of
  nesting. Elements with no element children are read for free; others draw on
  an allowance proportional to the tree and then on a text budget of their own.
  Past both, a record keeps a short prefix and the projection records
  `projection-copy-limit`.
- Label and referenced-id texts are charged when they are first read, whether
  an id has text is answered without building it, and what a label list costs
  is added up once.
