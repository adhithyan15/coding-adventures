- The terminal event's payload no longer carries `error.details`. Those details
  reach the immediate caller on `ToolResult`, but the event stream is a
  broadcast, and on an output-validation failure `details` holds one `path` per
  offending field built from the handler's own output object -- so a handler
  whose output was refused could broadcast arbitrary text to every sink by
  naming its fields carefully. Same covert channel as the one below, different
  field.
