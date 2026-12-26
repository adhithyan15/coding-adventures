### Changed

* `UsbFacts` writes its own `Debug`: the device ID stays hidden, the status reply
  shows as a byte count, and a serial the device ID declares is scrubbed from the manufacturer
  and product names (the derived `Debug` printed all three). Refs #22774, #22777.
* Added `UsbFacts::serials()`. New dependency: `device-identity`.
