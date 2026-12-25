- Script end tags that reach EOF after whitespace, attributes, quoted attribute
  data, or a trailing solidus now report `eof-in-tag` while preserving their
  literal-text recovery in normal and escaped script data.
