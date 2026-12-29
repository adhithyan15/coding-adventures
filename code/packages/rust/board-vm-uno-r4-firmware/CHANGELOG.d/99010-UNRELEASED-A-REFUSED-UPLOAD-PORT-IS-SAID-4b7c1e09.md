### Changed

- A refused upload port is reported on stderr.  `parse_new_upload_port` returns
  the line as its error, and `smoke_port_after_upload_output` takes a sink.
