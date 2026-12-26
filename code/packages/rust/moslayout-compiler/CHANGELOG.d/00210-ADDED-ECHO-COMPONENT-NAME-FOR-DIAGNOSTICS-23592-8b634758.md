### Added — echo_component_name for diagnostics (#23592)

A component name made safe to repeat in an error message: control, format and
quote characters are escaped and it is cut after 80 characters with `…`. The
backend emitters use it for their name-mismatch refusals.

