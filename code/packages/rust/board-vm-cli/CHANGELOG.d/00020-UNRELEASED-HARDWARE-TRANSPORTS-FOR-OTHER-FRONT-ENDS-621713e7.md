## Unreleased - hardware transports for other front ends

- Add `open_hardware_transport`, which opens the serial, TCP or Bluetooth transport named by `ReplOptions` for another front end (`board-vm-session`). It refuses `sim://`, whose simulator here prints to standard output.
