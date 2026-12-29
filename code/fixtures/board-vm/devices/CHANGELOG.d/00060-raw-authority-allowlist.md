### Changed

- The refusal row for raw authority follows BVM26 §6's new wording: raw
  authority is refused on any endpoint but a serial port or the private
  `sim://`, not only on "a network or shared endpoint". BVM26 §7 and BVM04h
  §11 now grant it by a named list, so an endpoint they do not name fails
  closed. The row's error (`config`, nothing sent) is unchanged.
