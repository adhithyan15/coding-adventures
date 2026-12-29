## Unreleased: the resource destructors are netted

- A panic while the BEAM frees a simulated board or a serial port is caught
  in the destructor, instead of aborting the VM (#24263).
