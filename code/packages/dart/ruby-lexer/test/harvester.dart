/// The reference string-literal harvester, verbatim port.
///
/// Shared by the differential tests and `tool/regen_fixtures.dart`.
library;

/// Rust `char::is_whitespace` set, for the line-continuation rule.
/// (Dart's `trim` also strips U+FEFF, so the set is spelled out.)
const Set<int> _harvWs = <int>{
  0x09,
  0x0A,
  0x0B,
  0x0C,
  0x0D,
  0x20,
  0x85,
  0xA0,
  0x1680,
  0x2000,
  0x2001,
  0x2002,
  0x2003,
  0x2004,
  0x2005,
  0x2006,
  0x2007,
  0x2008,
  0x2009,
  0x200A,
  0x2028,
  0x2029,
  0x202F,
  0x205F,
  0x3000,
};

/// Every string literal in a Rust source file, unescaped.
///
/// Verbatim port of the reference harvester, warts and all (no
/// block-comment handling, forgiving escapes). One documented
/// difference: the `r`-prefix guard uses ASCII alphanumerics where the
/// reference uses Unicode alphanumerics. The harvested file contains
/// no non-ASCII alphanumeric directly before `r"`/`r#` (checked), so
/// the harvest is identical.
List<String> rustStringLiterals(String src) {
  final c = src.runes.toList();
  final out = <String>[];
  var i = 0;
  bool ident(int ch) =>
      (ch >= 0x30 && ch <= 0x39) ||
      (ch >= 0x41 && ch <= 0x5A) ||
      (ch >= 0x61 && ch <= 0x7A) ||
      ch == 0x5F;
  int? at(int k) => k < c.length ? c[k] : null;
  while (i < c.length) {
    final ch = c[i];
    if (ch == 0x2F && at(i + 1) == 0x2F) {
      while (i < c.length && c[i] != 0x0A) {
        i += 1;
      }
    } else if (ch == 0x27) {
      if (at(i + 1) == 0x5C) {
        i += 2;
        while (i < c.length && c[i] != 0x27) {
          i += 1;
        }
        i += 1;
      } else if (at(i + 2) == 0x27) {
        i += 3;
      } else {
        i += 1;
      }
    } else if (ch == 0x72 &&
        (i == 0 || !ident(c[i - 1])) &&
        (at(i + 1) == 0x22 || at(i + 1) == 0x23)) {
      var j = i + 1;
      var hashes = 0;
      while (at(j) == 0x23) {
        hashes += 1;
        j += 1;
      }
      if (at(j) != 0x22) {
        i += 1;
        continue;
      }
      j += 1;
      final start = j;
      while (j < c.length) {
        if (c[j] == 0x22) {
          var ok = true;
          for (var h = 1; h <= hashes; h++) {
            if (at(j + h) != 0x23) {
              ok = false;
              break;
            }
          }
          if (ok) {
            break;
          }
        }
        j += 1;
      }
      if (j >= c.length) {
        return out;
      }
      out.add(String.fromCharCodes(c, start, j));
      i = j + 1 + hashes;
    } else if (ch == 0x22) {
      final s = StringBuffer();
      var j = i + 1;
      while (j < c.length && c[j] != 0x22) {
        if (c[j] != 0x5C) {
          s.writeCharCode(c[j]);
          j += 1;
          continue;
        }
        j += 1;
        final e = at(j);
        if (e == 0x6E) {
          s.write('\n');
        } else if (e == 0x74) {
          s.write('\t');
        } else if (e == 0x72) {
          s.write('\r');
        } else if (e == 0x30) {
          s.writeCharCode(0);
        } else if (e == 0x78) {
          var hex = '';
          if (j + 1 < c.length) {
            hex += String.fromCharCode(c[j + 1]);
          }
          if (j + 2 < c.length) {
            hex += String.fromCharCode(c[j + 2]);
          }
          final v = int.tryParse(hex, radix: 16);
          if (v != null) {
            s.writeCharCode(v);
          }
          j += 2;
        } else if (e == 0x75) {
          var close = -1;
          for (var k = j; k < c.length; k++) {
            if (c[k] == 0x7D) {
              close = k;
              break;
            }
          }
          if (close < 0) {
            close = j;
          }
          final hexStart = j + 2 < close ? j + 2 : close;
          var hex = '';
          for (var k = hexStart; k < close; k++) {
            hex += String.fromCharCode(c[k]);
          }
          final v = int.tryParse(hex, radix: 16);
          if (v != null &&
              v >= 0 &&
              v <= 0x10FFFF &&
              !(v >= 0xD800 && v <= 0xDFFF)) {
            s.writeCharCode(v);
          }
          j = close;
        } else if (e == 0x0A) {
          while (j + 1 < c.length && _harvWs.contains(c[j + 1])) {
            j += 1;
          }
        } else if (e != null) {
          s.writeCharCode(e);
        }
        j += 1;
      }
      out.add(s.toString());
      i = j + 1;
    } else {
      i += 1;
    }
  }
  return out;
}
