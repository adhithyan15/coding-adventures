# Changelog

All notable changes to this package will be documented in this file.

## Unreleased

- Changed: migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`)
  to `@coding-adventures/test-bootstrap` + native Node test runner
  (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via
  `tsconfig.test.json` (`dist-test/`).
- Changed: updated `BUILD`, added `BUILD_windows`, updated `package-lock.json`
  to build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

## [0.1.0] - 2026-04-12

### Added

- RFC 1738 URL parsing (scheme, userinfo, host, port, path, query, fragment)
- Relative URL resolution (RFC 1808)
- Percent-encoding and decoding with UTF-8 support
- Default port lookup (http=80, https=443, ftp=21)
- IPv6 bracket notation support
- Dot-segment removal (RFC 3986 S5.2.4)
- Opaque URI support (mailto:, etc.)
- Error classes: UrlError, MissingScheme, InvalidScheme, InvalidPort, InvalidPercentEncoding, EmptyHost, RelativeWithoutBase
- 49 unit tests
