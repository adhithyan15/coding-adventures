- **A host offered no tools is told the catalog is unavailable** (D18V V-D2c).
  `ListModelTools` with an empty set now fails with `Unavailable`, which the
  host answers by completing without tools, where it used to build a response
  the protocol cannot encode.
