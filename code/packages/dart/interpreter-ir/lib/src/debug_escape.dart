/// Rust `{:?}` string escaping shared by the lane.
///
/// Not exported from the package barrel: an internal helper.
library;

/// Escape [s] like Rust's `{:?}` Debug format for strings.
///
/// Covers C0 controls (with short forms), DEL, and the C1 controls.
/// Other non-ASCII prints raw, exactly like the reference.
String debugEscape(String s) {
  final out = StringBuffer();
  for (final rune in s.runes) {
    if (rune == 0x22) {
      out.write('\\"');
    } else if (rune == 0x5C) {
      out.write('\\\\');
    } else if (rune == 0x0A) {
      out.write('\\n');
    } else if (rune == 0x0D) {
      out.write('\\r');
    } else if (rune == 0x09) {
      out.write('\\t');
    } else if (rune == 0x00) {
      out.write('\\0');
    } else if (rune < 0x20 || rune == 0x7F) {
      out.write('\\x${rune.toRadixString(16).padLeft(2, '0')}');
    } else if (rune >= 0x80 && rune <= 0x9F) {
      out.write('\\u{${rune.toRadixString(16)}}');
    } else {
      out.writeCharCode(rune);
    }
  }
  return out.toString();
}
