## Text and Heading on the roster (UI97 brick 4)

- `Primitive::Text` and `Primitive::Heading`, with their semantics tables.
- `ShownText` (`authored_shown!`, `NameSlot::shown`): drawn text that is its
  own name, at most 4,096 characters.
- `HeadingLevel` with `HeadingLevelError`; `Node::text`, `Node::heading`,
  `Node::level` and `AgentNode::level` (a new public field).
- `TextError::TooManyChars` (a new variant).
