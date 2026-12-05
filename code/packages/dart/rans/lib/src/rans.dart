/// Range Asymmetric Numeral Systems entropy coder: frequency
/// tables, a streaming encoder, and a streaming decoder.
library;

import 'dart:typed_data';

/// Crate version, mirroring the reference.
const String version = '0.1.0';

// ─── AnsTable ───────────────────────────────────────────────────────────

/// A precomputed rANS frequency table for a fixed alphabet.
///
/// Table size M = 2^k is the smallest power of two ≥ both the symbol
/// count and the count total (capped at 2^16); frequencies scale by
/// largest remainder to sum exactly to M.
class AnsTable {
  AnsTable._(
    this._n,
    List<int> freq,
    List<int> cumfreq,
    this._m,
    this._log2m,
    List<int> decodeSym,
    List<int> decodeFreq,
    List<int> decodeCumfreq,
  )   : _freq = freq,
        _cumfreq = cumfreq,
        _decodeSym = decodeSym,
        _decodeFreq = decodeFreq,
        _decodeCumfreq = decodeCumfreq;

  /// Builds a table from raw (unnormalized) symbol counts.
  ///
  /// Throws a [FormatException] with the reference's exact message
  /// when counts are empty, all zero, exceed 256 symbols, would need
  /// M above 2^16, or leave a zero frequency. Counts outside u32
  /// range throw [RangeError] (the `u32` type cannot express them).
  factory AnsTable(List<int> counts) {
    if (counts.isEmpty) {
      throw const FormatException('AnsTable: counts must not be empty');
    }
    if (counts.length > 256) {
      throw FormatException(
          'AnsTable: alphabet size ${counts.length} exceeds 256');
    }
    for (final c in counts) {
      if (c < 0 || c > 0xFFFFFFFF) {
        throw RangeError('AnsTable: count $c out of u32 range');
      }
    }

    final n = counts.length;
    var total = 0;
    for (final c in counts) {
      total += c;
    }
    if (total == 0) {
      throw const FormatException('AnsTable: all counts are zero');
    }

    // Smallest M = 2^k with M >= n and M >= total (u64 headroom in
    // the reference; Dart ints hold the ~2^40 maximum exactly).
    var minM = n;
    if (total > minM) minM = total;
    if (minM > (1 << 16)) {
      throw FormatException(
          'AnsTable: normalized table size M would exceed 2^16 (min_m = $minM). '
          'Reduce the alphabet size or scale down the input counts.');
    }
    var log2m = 0;
    var mWide = 1;
    while (mWide < minM) {
      log2m += 1;
      mWide <<= 1;
    }
    final m = mWide;

    // Largest-remainder normalization to sum exactly to m.
    final freq = [
      for (final c in counts) (c * m) ~/ total,
    ];
    var remainder = m;
    for (final f in freq) {
      remainder -= f;
    }

    // Zero-freq symbols first, then descending fractional part.
    // Rust's sort is stable; Dart's is not, so ties break by index
    // explicitly -- exactly the stable order.
    final order = [for (var i = 0; i < n; i++) i];
    int fracOf(int i) => (counts[i] * m) % total;
    order.sort((a, b) {
      final aZero = freq[a] == 0 ? 1 : 0;
      final bZero = freq[b] == 0 ? 1 : 0;
      if (aZero != bZero) {
        return bZero.compareTo(aZero); // zero-freq first
      }
      final fa = fracOf(a);
      final fb = fracOf(b);
      if (fa != fb) {
        return fb.compareTo(fa); // descending fractional part
      }
      return a.compareTo(b); // stable-order tiebreak
    });

    for (final i in order) {
      if (remainder == 0) {
        break;
      }
      freq[i] += 1;
      remainder -= 1;
    }

    // Validate: every symbol now has freq >= 1.
    for (var i = 0; i < n; i++) {
      if (freq[i] == 0) {
        throw FormatException(
            'AnsTable: symbol $i has zero frequency after normalization '
            '(supply at least one count per alphabet symbol)');
      }
    }

    // Cumulative frequencies (with trailing sentinel, then dropped).
    final cumAll = List<int>.filled(n + 1, 0);
    for (var i = 0; i < n; i++) {
      cumAll[i + 1] = cumAll[i] + freq[i];
    }
    assert(cumAll[n] == m, 'frequencies must sum to m');

    // Flat decode table over [0, M).
    final decodeSym = List<int>.filled(m, 0);
    final decodeFreq = List<int>.filled(m, 0);
    final decodeCumfreq = List<int>.filled(m, 0);
    for (var sym = 0; sym < n; sym++) {
      final lo = cumAll[sym];
      final hi = cumAll[sym + 1];
      for (var slot = lo; slot < hi; slot++) {
        decodeSym[slot] = sym;
        decodeFreq[slot] = freq[sym];
        decodeCumfreq[slot] = cumAll[sym];
      }
    }

    return AnsTable._(
      n,
      freq,
      cumAll.sublist(0, n),
      m,
      log2m,
      decodeSym,
      decodeFreq,
      decodeCumfreq,
    );
  }

  final int _n;
  final List<int> _freq;
  final List<int> _cumfreq;
  final int _m;
  final int _log2m;
  final List<int> _decodeSym;
  final List<int> _decodeFreq;
  final List<int> _decodeCumfreq;

  /// Table size M = 2^k.
  int get m => _m;

  /// log2(M).
  int get log2m => _log2m;

  /// Number of symbols in the alphabet.
  int get alphabetSize => _n;

  /// Normalized frequency of symbol [s] (null when out of range).
  int? freq(int s) => (s < 0 || s >= _n) ? null : _freq[s];

  /// Cumulative frequency of symbol [s] (null when out of range).
  int? cumfreq(int s) => (s < 0 || s >= _n) ? null : _cumfreq[s];
}

// ─── Encoder ────────────────────────────────────────────────────────────

/// rANS streaming encoder.
///
/// Symbols must be pushed in **reverse** order; [finish] returns the
/// compressed stream. Like the reference (which consumes `self`), an
/// encoder must not be reused after [finish].
class RansEncoder {
  /// Creates an encoder over [table] with state x = M.
  RansEncoder(this.table) : x = table.m;

  /// The frequency table.
  final AnsTable table;

  /// ANS state x. Provably below 2^25 (renormalization caps it at
  /// `f * 256`, and one step from there stays under `257 * M`), so a
  /// plain int is exact.
  int x;

  /// Bytes collected during renormalization, newest first.
  final List<int> _pending = [];

  /// Encodes one symbol in `[0, alphabetSize)`.
  ///
  /// Throws [RangeError] for out-of-range symbols (the reference
  /// panics with the same text).
  void put(int symbol) {
    final n = table.alphabetSize;
    if (symbol < 0 || symbol >= n) {
      throw RangeError(
          'RansEncoder::put: symbol $symbol out of range (alphabet size $n)');
    }

    final f = table._freq[symbol];
    final m = table.m;

    // Renormalize: shrink x below f * 256, emitting low bytes.
    final upperBound = f << 8; // f * b where b = 256
    while (x >= upperBound) {
      _pending.add(x & 0xFF);
      x >>= 8;
    }

    // ANS step: x -> (x / f) * M + cumfreq[s] + (x % f).
    final q = x ~/ f;
    final r = x % f;
    x = q * m + table._cumfreq[symbol] + r;
  }

  /// Flushes the encoder, returning the compressed byte stream.
  ///
  /// The final state goes first as 8 big-endian bytes (full u64, like
  /// the reference -- never truncated), then the renormalization
  /// bytes in forward order. Must not be reused afterwards.
  Uint8List finish() {
    // Push state bytes LSB-first; the reverse below makes them
    // big-endian in the output.
    for (var shift = 0; shift < 64; shift += 8) {
      _pending.add((x >> shift) & 0xFF);
    }
    // Collected newest-first; reverse to decode-time order.
    final out = _pending.reversed.toList();
    return Uint8List.fromList(out);
  }
}

// ─── Decoder ────────────────────────────────────────────────────────────

/// rANS streaming decoder over bytes from [RansEncoder.finish].
///
/// Symbols come out in forward order via [get].
class RansDecoder {
  RansDecoder._(this.table, this._data, this._x) : _pos = 8;

  /// Creates a decoder over [data] (at least the 8-byte header).
  ///
  /// Throws a [FormatException] with the reference's exact message
  /// when [data] is shorter than 8 bytes.
  factory RansDecoder(AnsTable table, Uint8List data) {
    if (data.length < 8) {
      throw FormatException(
          'RansDecoder: data too short (${data.length} bytes, need at least 8 for the state header)');
    }
    // Big-endian u64 header. BigInt: hostile headers may exceed
    // int64, and every op below must match u64 arithmetic exactly.
    var x = BigInt.zero;
    for (var i = 0; i < 8; i++) {
      x = (x << 8) | BigInt.from(data[i]);
    }
    return RansDecoder._(table, data, x);
  }

  /// The frequency table.
  final AnsTable table;

  final Uint8List _data;

  /// Current ANS state (full u64 range).
  BigInt _x;

  /// Read cursor into [_data] (just past the header).
  int _pos;

  /// Decodes and returns the next symbol.
  ///
  /// Reading past the encoded symbols yields garbage (padding zeros),
  /// like the reference -- use [isExhausted] to check first.
  int get() {
    final m = BigInt.from(table.m);

    // Step 1: look up slot = x % M.
    final slot = (_x % m).toInt();
    final sym = table._decodeSym[slot];
    final f = BigInt.from(table._decodeFreq[slot]);
    final cf = BigInt.from(table._decodeCumfreq[slot]);

    // Step 2: ANS inverse step.
    _x = f * (_x ~/ m) + (_x % m) - cf;

    // Step 3: renormalize back into [M, 256*M).
    while (_x < m) {
      final BigInt byte;
      if (_pos < _data.length) {
        byte = BigInt.from(_data[_pos]);
        _pos += 1;
      } else {
        byte = BigInt.zero; // padding zeros if stream ends early
      }
      _x = (_x << 8) | byte;
    }

    return sym;
  }

  /// Whether all stream bytes are consumed.
  ///
  /// Symbols may remain even then: the final state encodes the last
  /// few symbols without needing more bytes.
  bool isExhausted() => _pos >= _data.length;
}
