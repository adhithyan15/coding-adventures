- Require the section rather than defaulting an absent one to an empty list.
  Manifest v3 requires `allowed_tools` so that "calls no tools" is declared
  instead of defaulted into; an optional section here would put the default back
  one layer up and undo that.
