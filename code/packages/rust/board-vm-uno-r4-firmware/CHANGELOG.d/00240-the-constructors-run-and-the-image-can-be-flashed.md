- Fixed (#24278): C++ global constructors never ran, leaving `Wire`, `Wire1`
  and `SPI` zeroed, and the unplaced `.init_array` made the SerialUSB image's
  raw binary 512 MB. A linker fragment keeps the table in flash, every image
  runs it first, `uno-r4-image-check` and the artifact tool refuse an image
  that loads outside flash or never walks the table, and
  `uno-r4-constructor-probe` gives the check (and a board) a constructor.
