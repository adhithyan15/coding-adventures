### Fixed

- Finding the `html`, `head` and `body` elements no longer searches the tree
  for every token: elements in the head, templates, runs of comments and
  processing instructions, and tokens after a closed frameset now cost linear
  time (#23739).
- Attributes from repeated `<html>` and `<body>` tags are merged, and the
  document shell is assembled, with sets of names rather than by scanning the
  attribute list once per attribute.
- Asking whether an open element is a fragment context reads one attribute,
  not all of them.
