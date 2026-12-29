## Unreleased — the Uno R4's abilities are types (BVM22a step 3.1b)

- **Breaking.** `UnoR4Board<B>` is `UnoR4Board<V, B>`, with `V` the marker
  type `Minima` or `Wifi`; the `variant` field is gone, and `UnoR4Device`
  takes the same two parameters. The enum that names a board as a value is
  now `UnoR4Model`; `UnoR4Variant` is the sealed trait of the markers.
- **Breaking.** `UnoR4Backend` keeps only GPIO, the clock and
  `release_gpio`. Each other feature is its own trait
  (`UnoR4PwmBackend`, `UnoR4I2cBackend`, ...), with no default methods; the
  15 `supports_*` methods and the defaulted operations are gone. A backend
  says which it has with an associated type per feature, `Present` or
  `Absent` (in `backend.rs`); `Present` without the trait does not compile.
- `UnoR4Board::CAPABILITIES` is a constant computed from the two types.
- `led_matrix` is now advertised only when the variant has a matrix **and**
  the backend has the matrix trait. Before, a WiFi board advertised it over
  any backend, and a backend without one refused the frame. Both firmware
  backends have it, so their `CAPS_REPORT` bytes are unchanged.
- The test backends implement the traits of what they offer. Every assertion
  is unchanged; the sweeps over both variants now instantiate once per type.
