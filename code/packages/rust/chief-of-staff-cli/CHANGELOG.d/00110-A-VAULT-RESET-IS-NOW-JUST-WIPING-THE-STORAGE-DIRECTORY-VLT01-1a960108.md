- A vault reset is now just wiping the storage directory (VLT01 F12). The
  next `vault put` initializes a new vault, with a new vault id, and resets
  the anchor next to the KEK. A new end-to-end test checks two things: the
  daemon loads the new vault, and the old vault, put back whole, is refused
  as `Tamper`.
