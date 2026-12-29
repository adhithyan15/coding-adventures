- The boot clock check starts LOCO when the bootloader left it stopped, waits
  1 ms and then measures; only a LOCO that still does not tick refuses runs
  (#24266). `BootClockProbe` gained the oscillator and timer steps.
