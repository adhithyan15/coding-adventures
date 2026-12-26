- The payload now lives in a private `custody` module reachable only through an
  accessor that requires proof of admission, so "refuse before materializing"
  cannot be reordered from anywhere else in the crate.

