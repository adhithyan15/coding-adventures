---
category: Rust & Native Extensions
---

# Cairo font bindings must reject decoded NUL before FFI

A font recipe may be percent-encoded for a paint binding and still contain an
embedded zero after decoding. Passing that string to Cairo's C-string API can
panic in the safe wrapper. Validate the decoded family before selecting the
font, reject empty names as well, and exercise malformed public render input
through the actual native painter inside a panic-catching regression test.
Also document that Cairo and Fontconfig can read host font configuration and
font files beyond the package's direct FFI capability entry; a requested font
recipe does not identify or confine the physical file.
