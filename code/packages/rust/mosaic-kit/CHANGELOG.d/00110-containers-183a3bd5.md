### Column, Row and Group (UI97 brick 5)

- `Kit::column`, `Kit::row` and `Kit::group`, with the `Column`, `Row` and
  `Group` props. Every `Kit` must now implement them, and `Kit::Node` must
  implement `Nested`.
- `Children`: the children in reading order, bounded where they are built (at
  most 1,024 of them, 63 levels and 9,999 nodes), with `ContainerError`.
