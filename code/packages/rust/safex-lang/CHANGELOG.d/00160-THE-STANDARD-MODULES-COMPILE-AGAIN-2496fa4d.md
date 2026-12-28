## The standard modules compile again

- A run that only fills, such as the middle of a DNS label (`alnum, optional
  (between 0 and 61 of (alnum or "-"), alnum)`), was read as a separator that
  may be empty, and refused (`SFX-AMBIG-004`). That refused `email_address`
  in all four forms, `host_name`, `http_url` and `http_url_text`.
- A list of `host_name` or `http_url_text` ran out of the list-check budget
  (`SFX-LIM-007`). The check now searches first with every look-around and
  position test ignored, which can only find more splits, and searches the
  list as written only if that finds one. The budgets are unchanged.
- A copy of `safex-std`'s modules is now compiled in the tests, alone and as
  lists at each safe separator.
- SAFEX20 §15.4: the two rows with tests are `Modelled`, not `not-live`.
