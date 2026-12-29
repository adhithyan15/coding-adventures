- The boot clock check's bounds are derived from the HOCO and LOCO tolerances
  plus a 4% margin (39.3 to 59.9 MHz; the top had none), it checks `PCKC`,
  `PCKD` and `FCK` as well, and `fault_led_lit` gives an unfit board its own
  blink (#24266).
