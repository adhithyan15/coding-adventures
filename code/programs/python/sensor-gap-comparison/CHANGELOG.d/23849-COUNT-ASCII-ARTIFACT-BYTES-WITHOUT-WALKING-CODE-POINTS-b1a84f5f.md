Count ASCII artifact bytes without walking code points.

Use string length for ASCII UTF-8 bounds and count each string once before
emission; retain Unicode checks, canonical wire bytes, and aggregate limits.
