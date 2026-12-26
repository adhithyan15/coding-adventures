- Add `OpenWithReceipt` so failed reader admission preserves one attempted
  handle-close result while legacy `Open` keeps returning the primary error.
