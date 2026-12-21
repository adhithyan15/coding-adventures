- Treat an ABSENT output schema as `Any` on an agent surface. `output_schema:
  None` skipped output validation entirely -- not the shape check, not the
  identity walk -- and `check_registration` pins canonical definitions for
  BUILT-IN ids only, so a host-local tool could register schemaless and return
  anything. A one-field opt-out of the control.
