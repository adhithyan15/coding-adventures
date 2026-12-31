## PNG adapter limit

- The `png` adapter used by `sweep` is held to the same ceiling of 2^26 pixels
  as the JPEG and GIF adapters, whatever its caller asks for.
