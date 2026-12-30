---
category: CI & GitHub Actions
---

# Use the Mach-O path before the lipo architecture command

The first MosaicBook preview verification put the executable path after the
arguments to `lipo -verify_arch`. Xcode's lipo treated that path as another
architecture flag. The extracted app was valid and the verification still
failed. Call `lipo "$binary" -archs` and compare the returned slices with the
release declaration. A check for the presence of arm64 alone accepts a
universal binary, even when the release manifest declares an arm64-only app.
