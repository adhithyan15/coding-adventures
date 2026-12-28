### Column, Row and Group on the roster (UI97 brick 5)

- `Primitive::Column`, `Primitive::Row` and `Primitive::Group`, with their
  semantics tables, and `Node::group` for a named group.
- `DEFAULT_MAX_DEPTH` (64) and `DEFAULT_MAX_NODES` (10,000): the values
  `Limits::default` already had, now named so that a kit can derive its bounds.
