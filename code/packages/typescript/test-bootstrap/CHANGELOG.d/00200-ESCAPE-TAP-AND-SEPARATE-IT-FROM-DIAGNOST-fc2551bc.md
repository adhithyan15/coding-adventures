### Escape TAP and separate it from diagnostics

- Fixed: an invalid test id was written raw into `Bail out!`, so an id with a line break could forge TAP lines (CWE-117).
- New `HostTapOut` port (typed records) and `tapText`; `HostReport` is now only for diagnostics. Ids and messages are escaped as `host-tap-out` fixes; output for ids and messages without control, line-separator or bidi characters is unchanged.
