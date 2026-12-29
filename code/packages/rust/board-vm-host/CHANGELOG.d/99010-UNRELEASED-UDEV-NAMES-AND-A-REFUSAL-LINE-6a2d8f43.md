### Changed

- A `/dev/serial/by-id/` entry may use udev's whole character set
  (`# + - . : = @ _` and `\xNN`), so an ESP32 whose name holds its MAC is a
  port.  `uploaded_port` is now `upload_report`, which tells a refused report
  from none; `Refused` is the line for it.
