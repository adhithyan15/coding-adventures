## [Unreleased] - Security hardening

### Security

- CWE-93: CR, LF and NUL are refused in `host`, `serverName`, `operPassword` and MOTD lines. A MOTD line containing CR LF reached clients as a separate protocol line.
- CWE-770 / CWE-400: the MOTD is limited to 1000 lines and each string to 512 characters. `motd: new Array(2 ** 32 - 1)` aborted the Node process on a native allocation.
- CWE-20 / CWE-190: `port` and `maxConnections` must be integers in range. `port: NaN` silently became 0 and `maxConnections: 2 ** 32 + 1` became 1.
- CWE-20 / CWE-703: an addon or server handle without the expected methods is rejected, and a load failure keeps the original error as `cause`.
- New exports `createNativeLoader(require)` and `ADDON_SPECIFIER`, so the search path and load failures are tested with a fake `require`.

