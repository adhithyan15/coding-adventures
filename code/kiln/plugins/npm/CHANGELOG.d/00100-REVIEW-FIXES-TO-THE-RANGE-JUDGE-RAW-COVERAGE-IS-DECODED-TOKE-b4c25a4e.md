- Review fixes to the range judge: raw coverage is decoded token by token, with
  strict keys and limits applied before memory is held; a source is matched to
  exactly its own built file; a `//` inside a string no longer hides the rest of
  an unmapped line.
