### Changed

- `board_reset` is part of the exchange set, so `schedule` and `every` no
  longer list it themselves. New invariant `I24`: every kind a board code for
  any request maps to is in `exchange_raises`.
- Each sensor `open` lists `closed` and `config`, and each sensor `read` lists
  `config` (a clock that goes wrong; an owner decision). `bme280` `open` and
  `lsm6dsox` `read` list `not_ready`.
- `load_json` refuses nesting deeper than 800 itself: Python 3.14's parser
  does not.
- One BME280 vector: humidity clamped at 100 from a count below all ones.
