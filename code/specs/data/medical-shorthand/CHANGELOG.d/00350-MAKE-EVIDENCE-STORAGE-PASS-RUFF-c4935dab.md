- Make the evidence storage verifier and its tests pass ruff, with no behaviour change.
  Imports are sorted and one nested `with` is merged. A non-object JSON document
  still raises `ValueError`, with the lint rule suppressed and the reason noted.
