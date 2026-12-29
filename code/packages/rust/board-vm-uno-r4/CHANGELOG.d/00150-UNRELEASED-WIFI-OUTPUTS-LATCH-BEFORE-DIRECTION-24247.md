## Unreleased: opening a WiFi output no longer drives it (#24247)

- `wifi_gpio::configure(Output)` leaves the pin an undriven input and records
  the claim in the new `WifiPinClaims`; the first `write` sets level and
  direction in one register write. It drove the pin low at open before.
- A pin is taken from a peripheral in two writes (`PMR` first), and the
  read-back compares every bit but the input level.
