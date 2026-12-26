### Added — echo_mismatched_names for diagnostics (#23592)

The two names of a component-name mismatch, made safe to repeat in an error:
non-ASCII, control, quote and backslash characters are escaped, each name is cut
after 80 characters with `…(+N chars)`, and two names that differ never echo
alike. The backend emitters use it for their name-mismatch refusals.

