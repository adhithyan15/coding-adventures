- Every image that starts a VM checks the CPU clock at boot, before reading it
  (#24266). On a fault the UART and serial-USB servers refuse every run with
  `board_fault` and the reason, the probes report failure and the blink smoke
  runs nothing. Not yet run on a board.
