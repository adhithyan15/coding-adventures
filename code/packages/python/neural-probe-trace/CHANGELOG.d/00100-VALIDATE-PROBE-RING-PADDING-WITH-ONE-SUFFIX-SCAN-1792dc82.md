### Validate probe ring padding with one suffix scan

Decode checks occupied slots in order and verifies unused steps and bitmaps
in one in-place scan, preserving canonical wire bytes and refusal order.
