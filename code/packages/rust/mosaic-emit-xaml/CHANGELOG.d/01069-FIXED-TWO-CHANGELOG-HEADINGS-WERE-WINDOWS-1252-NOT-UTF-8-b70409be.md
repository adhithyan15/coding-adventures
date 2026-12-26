### Fixed — two changelog headings were Windows-1252, not UTF-8

- The headings of the 00970 row-headers entry and the 00980 keyboard
  activation entry held byte 0x97, the Windows-1252 em dash, which is not
  valid UTF-8. Readers decoded it as U+FFFD. Both now hold the UTF-8 em dash
  (U+2014). doc-shard now refuses invalid UTF-8 instead of silently replacing
  it, which is how this was found (REPO01 1b). Documentation only.
