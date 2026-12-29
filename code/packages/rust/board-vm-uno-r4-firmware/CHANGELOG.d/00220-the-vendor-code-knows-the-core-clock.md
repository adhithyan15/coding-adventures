- Fixed: the linked serial-USB image never set `SystemCoreClock`, so the FSP
  computed every clock from 0: the ADC's stabilisation delay was skipped, and
  PWM periods and SPI bit rates came from a zero clock. `main` now sets it to
  48 MHz before any vendor call, and the C++ bridge asserts the core's clock
  configuration matches (#24262). Not yet checked on a board.
