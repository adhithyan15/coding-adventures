### Changed — `[package].version` is strict SemVer

The shape regex (`^\d+\.\d+\.\d+(-[A-Za-z0-9.-]+)?$`) is replaced by
`Version::parse`, the same parser requirements are compared with. It refuses
what the regex let through: leading zeros (`01.0.0`, `1.0.0-01`), empty
pre-release identifiers (`1.0.0-a..b`) and non-ASCII digits (Rust's `\d` is
Unicode-aware). Every `mosaic-package.toml` in the repository already
complies; `mosaic-package-resolver`'s repository-wide test checks that.

