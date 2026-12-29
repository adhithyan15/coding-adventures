## [Unreleased] - the boot clock check drives AGT0 by the manual (#24266)

- Changed: AGT0 is now driven as the RA4M1 hardware manual (R01UH0887EJ0110
  Rev.1.10) says: module stop bit set except while AGT0 is accessed, as a
  LOCO count source requires (§23.4.10); every register the count depends on
  is written, compare and pin outputs off; count-source waits around the
  source change and after a forced stop.
