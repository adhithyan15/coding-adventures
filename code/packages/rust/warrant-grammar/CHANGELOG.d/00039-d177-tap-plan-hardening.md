## Fixed

- The shared `warrant_negctl.py` judge validates plan counts and point ordinals against observed TAP points without allocating a range from the untrusted declared count or converting arbitrary-length numeric tokens with `int()`. Leading zeroes and Unicode decimal digits retain their existing numeric behavior; this does not bound captured child output.
