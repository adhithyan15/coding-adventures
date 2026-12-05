/// VP8 boolean arithmetic range encoder and decoder (RFC 6386
/// §7.3): single bits with per-bit probabilities.
library;

import 'dart:typed_data';

/// Crate version, mirroring the reference.
const String version = '0.1.0';

// ─── Encoder ────────────────────────────────────────────────────────────

/// VP8 boolean range encoder.
///
/// Symbols are pushed with [writeBit]; [finish] flushes and returns
/// the compressed stream. Like the reference (which consumes `self`),
/// an encoder must not be reused after [finish].
class BoolEncoder {
  /// Creates an encoder in its initial state.
  BoolEncoder()
      : _bottom = 0,
        _range = 255,
        _bitCount = -24;

  /// Low end of the coding interval. Provably below 2^33 (masked to
  /// 24 bits every ≤8 shifts plus bounded additions), so a plain int
  /// is exact where the reference uses u64.
  int _bottom;

  /// Interval width, kept in [128, 255] after renormalization.
  int _range;

  /// Renormalization counter: starts at -24, emits a byte at 0, then
  /// resets to -8.
  int _bitCount;

  /// Encoded output bytes.
  final List<int> _output = [];

  /// Encodes one [bit] with [prob] = P(bit is 0) scaled to [0, 255].
  ///
  /// Throws [RangeError] when [prob] is outside a byte (the `u8`
  /// type cannot express it).
  void writeBit(bool bit, int prob) {
    if (prob < 0 || prob > 255) {
      throw RangeError('prob $prob out of byte range');
    }
    // Interval split point.
    final split = 1 + (((_range - 1) * prob) >> 8);

    if (bit) {
      // The true branch occupies the upper sub-interval.
      _bottom += split;
      _range -= split;
    } else {
      // The false branch occupies the lower sub-interval.
      _range = split;
    }

    // Renormalize: shift left until range >= 128, emitting one byte
    // for every 8 normalization steps.
    while (_range < 128) {
      _range <<= 1;
      _bottom <<= 1; // always shift; never mask mid-loop
      _bitCount += 1;

      if (_bitCount == 0) {
        // Top byte of `bottom` is fully determined -- emit it.
        _output.add((_bottom >> 24) & 0xFF);
        // Discard the emitted byte; keep the lower 24 bits.
        _bottom &= 0x00FFFFFF;
        _bitCount = -8; // 8 more shifts until next emit
      }
    }
  }

  /// Encodes [n] bits from [value] (MSB first) at uniform probability.
  ///
  /// [n] must be in `[0, 255]` (the `u8` domain) and [value] in u32
  /// range; violations throw [RangeError].
  void writeBits(int value, int n) {
    if (n < 0 || n > 255) {
      throw RangeError('n $n out of u8 range');
    }
    if (value < 0 || value > 0xFFFFFFFF) {
      throw RangeError('value $value out of u32 range');
    }
    for (var i = n - 1; i >= 0; i--) {
      final bit = ((value >> i) & 1) == 1;
      writeBit(bit, 128);
    }
  }

  /// Flushes the encoder, returning the compressed bytes.
  ///
  /// Clocks out 32 zero bits to push pending output through. Must not
  /// be reused afterwards.
  Uint8List finish() {
    // Flush remaining output by encoding 32 zero bits.
    for (var i = 0; i < 32; i++) {
      writeBit(false, 128);
    }
    return Uint8List.fromList(_output);
  }
}

// ─── Decoder ────────────────────────────────────────────────────────────

/// VP8 boolean range decoder over bytes from [BoolEncoder.finish].
///
/// Bits come out via [readBit] in the order encoded.
class BoolDecoder {
  /// Creates a decoder seeded from the first two bytes of [data].
  ///
  /// Short inputs seed partially (one byte) or to zero (empty),
  /// exactly like the reference -- despite its docstring, this never
  /// panics.
  BoolDecoder(Uint8List data)
      : _data = data,
        _pos = 2,
        _bitPos = 0,
        _range = 255,
        _value = data.length >= 2
            ? (data[0] << 8) | data[1]
            : data.length == 1
                ? data[0] << 8
                : 0;

  /// Source bytes.
  final Uint8List _data;

  /// Byte cursor past the seed bytes.
  int _pos;

  /// Bit offset within the current byte (0 = MSB).
  int _bitPos;

  /// Interval width, kept in [128, 255].
  int _range;

  /// Window register, masked to u32 after every shift (release-wrap
  /// parity: debug-mode Rust would panic past 2^32 on hostile
  /// streams instead).
  int _value;

  /// Decodes one bit with [prob] = P(bit is 0) scaled to [0, 255].
  ///
  /// Throws [RangeError] when [prob] is outside a byte. Reading past
  /// the encoded symbols yields garbage (zero padding), never throws.
  bool readBit(int prob) {
    if (prob < 0 || prob > 255) {
      throw RangeError('prob $prob out of byte range');
    }
    // Split the interval at the position for prob.
    final split = 1 + (((_range - 1) * prob) >> 8);

    // Scale split to the same fixed-point coordinate as value.
    final bigsplit = split << 8;

    final bool bit;
    if (_value >= bigsplit) {
      // Upper (1) sub-interval.
      _range -= split;
      _value -= bigsplit;
      bit = true;
    } else {
      // Lower (0) sub-interval.
      _range = split;
      bit = false;
    }

    // Renormalize: shift until range >= 128, pulling fresh bits.
    while (_range < 128) {
      _range <<= 1;
      _value = ((_value << 1) | _nextMsbBit()) & 0xFFFFFFFF;
    }

    return bit;
  }

  /// Decodes [n] uniform bits (MSB first) into an int.
  ///
  /// [n] must be in `[0, 32]` (the u32 result cannot hold more);
  /// violations throw [RangeError]. `n == 0` returns 0.
  int readBits(int n) {
    if (n < 0 || n > 32) {
      throw RangeError('n $n out of range 0..32');
    }
    var result = 0;
    for (var i = 0; i < n; i++) {
      result = (result << 1) | (readBit(128) ? 1 : 0);
    }
    return result;
  }

  /// Whether the byte cursor reached the end of the data.
  ///
  /// Bits may still decode afterwards: the value register holds a
  /// window of loaded bits, and missing bytes read as zeros.
  bool isExhausted() => _pos >= _data.length;

  /// Pulls the next MSB-first bit from the stream (0 past the end).
  int _nextMsbBit() {
    if (_pos >= _data.length) {
      // Pad exhausted stream with zeros.
      return 0;
    }
    final bit = (_data[_pos] >> (7 - _bitPos)) & 1;
    _bitPos += 1;
    if (_bitPos == 8) {
      _bitPos = 0;
      _pos += 1;
    }
    return bit;
  }
}
