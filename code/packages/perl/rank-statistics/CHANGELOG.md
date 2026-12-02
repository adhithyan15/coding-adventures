# Changelog

## 0.1.0

- Add non-mutating finite-sample median and exact median interval primitives.
- Validate subnormal, normal-boundary, and maximum finite midpoint behavior.
- Add bounded sign-enumeration oracle, wide reference vectors, and generated tests.
- Record Windows Devel::Cover evidence for the production module: 100.0% statement,
  72.7% branch, 33.3% condition, and 100.0% subroutine coverage.
- Declare the pure in-memory runtime capability profile.
- Prefer Strawberry Perl in `BUILD_windows` and prepend Strawberry's native `bin`/`c\bin` directories to `PATH` inside `tools/installed_consumer_smoke.pl` on Windows so `gmake` and `Makefile.PL` never resolve to Cygwin/MSYS Perl.
