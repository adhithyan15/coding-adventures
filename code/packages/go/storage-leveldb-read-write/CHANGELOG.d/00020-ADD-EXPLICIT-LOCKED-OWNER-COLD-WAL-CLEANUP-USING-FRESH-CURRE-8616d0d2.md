- Add explicit locked-owner cold WAL cleanup using fresh CURRENT, manifest,
  and directory discovery, with bounded same-owner retries after uncertain
  removal or directory-sync acknowledgements.

