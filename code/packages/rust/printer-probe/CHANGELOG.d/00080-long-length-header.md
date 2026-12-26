### Fixed

- A device ID behind a length header of 0x2000 or more was read as text, lost
  its model key and was ignored. It is now read as framed and refused when no
  model can be read (Refs #22782).
