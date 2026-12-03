import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'package:coding_adventures_sha512/coding_adventures_sha512.dart';
import 'package:coding_adventures_sha512/src/constants.dart';
import 'package:coding_adventures_sha512/src/messages.dart';
import 'package:coding_adventures_sha512/src/sha512.dart'
    show setHasherByteCountersForTesting;
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

final RegExp _idPattern = RegExp(r'^[a-z0-9]+(?:-[a-z0-9]+)*$');
final RegExp _hexLowerPattern = RegExp(r'^[0-9a-f]*$');
final RegExp _digestHexPattern = RegExp(r'^[0-9a-f]{128}$');
final RegExp _word64HexPattern = RegExp(r'^[0-9a-f]{16}$');
final RegExp _chunksCsvPattern = RegExp(r'^[1-9][0-9]*(?:,[1-9][0-9]*)*$');

void _expectThrows<E extends Object>(void Function() fn) {
  try {
    fn();
  } on E {
    return;
  }
  throw BootstrapAssertionError('expected $E to be thrown');
}

void _fail(String message) {
  throw BootstrapAssertionError(message);
}

File _findFixturesFile() {
  Directory current = Directory.current;
  for (var i = 0; i < 10; i++) {
    final candidate = File(
      '${current.path}/code/specs/fixtures/sha512-v1/cases.txt',
    );
    if (candidate.existsSync()) {
      return candidate;
    }
    final candidate2 = File('${current.path}/fixtures/sha512-v1/cases.txt');
    if (candidate2.existsSync()) {
      return candidate2;
    }
    current = current.parent;
  }
  throw StateError('Could not find sha512-v1/cases.txt');
}

String _readBoundedCorpus(File file, int maxBytes) {
  final raf = file.openSync(mode: FileMode.read);
  try {
    final buf = Uint8List(maxBytes + 1);
    final readTotal = raf.readIntoSync(buf);
    if (readTotal < 1 || readTotal > maxBytes) {
      throw ArgumentError(Sha512Messages.errCorpusOversized);
    }
    return utf8.decode(buf.sublist(0, readTotal), allowMalformed: false);
  } finally {
    raf.closeSync();
  }
}

Uint8List _parseHex(String hex) {
  if (hex.isEmpty) return Uint8List(0);
  final result = Uint8List(hex.length ~/ 2);
  for (var i = 0; i < result.length; i++) {
    result[i] = int.parse(hex.substring(i * 2, i * 2 + 2), radix: 16);
  }
  return result;
}

String _formatHex(List<int> bytes) {
  final sb = StringBuffer();
  for (final b in bytes) {
    sb.write(b.toRadixString(16).padLeft(2, '0'));
  }
  return sb.toString();
}

void _parseCorpus(String content) {
  final lines = content.split(RegExp(r'\r?\n'));
  var rowCount = 0;
  var vCount = 0;
  var lCount = 0;

  for (final line in lines) {
    final trimmed = line.trim();
    if (trimmed.isEmpty || trimmed.startsWith('#')) {
      continue;
    }
    rowCount++;
    final parts = trimmed.split('|');
    if (parts.length != 5) {
      throw ArgumentError(Sha512Messages.errCorpusMalformed);
    }
    final tag = parts[0];
    final id = parts[1];
    if (!_idPattern.hasMatch(id)) {
      throw ArgumentError(Sha512Messages.errCorpusMalformed);
    }

    if (tag == 'V') {
      vCount++;
      final inputHex = parts[2];
      final chunkCsv = parts[3];
      final expectedDigestHex = parts[4];

      if (!_hexLowerPattern.hasMatch(inputHex) ||
          (inputHex.length % 2 != 0) ||
          inputHex.length > 8192) {
        throw ArgumentError(Sha512Messages.errCorpusMalformed);
      }
      if (!_digestHexPattern.hasMatch(expectedDigestHex)) {
        throw ArgumentError(Sha512Messages.errCorpusMalformed);
      }
      final input = _parseHex(inputHex);
      if (input.isEmpty) {
        if (chunkCsv.isNotEmpty) {
          throw ArgumentError(Sha512Messages.errCorpusMalformed);
        }
      } else {
        if (chunkCsv.isEmpty || !_chunksCsvPattern.hasMatch(chunkCsv)) {
          throw ArgumentError(Sha512Messages.errCorpusMalformed);
        }
        final chunks = chunkCsv.split(',');
        if (chunks.length > 64) {
          throw ArgumentError(Sha512Messages.errCorpusMalformed);
        }
        var sum = 0;
        for (final c in chunks) {
          sum += int.parse(c);
        }
        if (sum != input.length) {
          throw ArgumentError(Sha512Messages.errCorpusMalformed);
        }
      }

      final digest = sha512(input);
      expect(digest.length).toEqual(64);
      expect(_formatHex(digest)).toEqual(expectedDigestHex);

      final hex = sha512Hex(input);
      expect(hex).toEqual(expectedDigestHex);

      final hasher = Sha512Hasher();
      if (chunkCsv.isNotEmpty) {
        final chunkStrs = chunkCsv.split(',');
        var offset = 0;
        for (final chunkStr in chunkStrs) {
          final chunkSize = int.parse(chunkStr.trim());
          final chunk = input.sublist(offset, offset + chunkSize);
          hasher.update(chunk);
          offset += chunkSize;
        }
      } else {
        hasher.update(input);
      }
      expect(hasher.hexDigest()).toEqual(expectedDigestHex);
    } else if (tag == 'L') {
      lCount++;
      final highStr = parts[2];
      final lowStr = parts[3];
      final expected = parts[4];

      if (!_word64HexPattern.hasMatch(highStr) ||
          !_word64HexPattern.hasMatch(lowStr)) {
        throw ArgumentError(Sha512Messages.errCorpusMalformed);
      }
      final high = BigInt.parse(highStr, radix: 16);
      final low = BigInt.parse(lowStr, radix: 16);

      if (expected == 'ERROR') {
        _expectThrows<Sha512Exception>(() => encodeBitLength(high, low));
      } else {
        if (!_hexLowerPattern.hasMatch(expected) || expected.length != 32) {
          throw ArgumentError(Sha512Messages.errCorpusMalformed);
        }
        final encoded = encodeBitLength(high, low);
        expect(encoded.length).toEqual(16);
        expect(_formatHex(encoded)).toEqual(expected);
      }
    } else {
      throw ArgumentError('${Sha512Messages.errCorpusMalformed}: $line');
    }
  }

  if (rowCount < 1 || rowCount > 64) {
    throw ArgumentError(Sha512Messages.errCorpusMalformed);
  }
  expect(vCount).toEqual(9);
  expect(lCount).toEqual(6);
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    // ─── FIPS 180-4 Neutral Conformance Corpus (cases.txt) ─────────────────
    ..add('corpus/exact_9_v_rows_and_6_l_rows_with_bounded_reader', (ctx) {
      final fixtureFile = _findFixturesFile();
      final content = _readBoundedCorpus(fixtureFile, 4096);
      _parseCorpus(content);
      return const Pass();
    })
    ..add('corpus/reader_fails_closed_on_oversized_and_empty_files', (ctx) {
      final tempDir = Directory.systemTemp.createTempSync('sha512_test_');
      final tempFile = File('${tempDir.path}/oversized.txt');
      tempFile.writeAsBytesSync(Uint8List(4097));
      try {
        _expectThrows<ArgumentError>(() => _readBoundedCorpus(tempFile, 4096));
      } finally {
        tempDir.deleteSync(recursive: true);
      }

      final emptyDir = Directory.systemTemp.createTempSync('sha512_empty_');
      final emptyFile = File('${emptyDir.path}/empty.txt');
      emptyFile.writeAsBytesSync(Uint8List(0));
      try {
        _expectThrows<ArgumentError>(() => _readBoundedCorpus(emptyFile, 4096));
      } finally {
        emptyDir.deleteSync(recursive: true);
      }
      return const Pass();
    })
    ..add('corpus/reader_fails_closed_on_malformed_rows', (ctx) {
      _expectThrows<ArgumentError>(
        () => _parseCorpus('X|unknown|1234|1|digest\n'),
      );
      _expectThrows<ArgumentError>(() => _parseCorpus('V|id|1234\n'));
      _expectThrows<ArgumentError>(
        () => _parseCorpus('V|id|AB|1|${'0' * 128}\n'),
      );
      _expectThrows<ArgumentError>(
        () => _parseCorpus('V|id|aa|1|${'A' * 128}\n'),
      );
      _expectThrows<ArgumentError>(
        () => _parseCorpus('V|id|aabb|1|${'0' * 128}\n'),
      );
      _expectThrows<ArgumentError>(
        () => _parseCorpus('V|ID_UPPER|aa|1|${'0' * 128}\n'),
      );
      _expectThrows<ArgumentError>(
        () => _parseCorpus(
          'L|id|000000000000000A|0000000000000000|00000000000000000000000000000000\n',
        ),
      );
      _expectThrows<ArgumentError>(() => _parseCorpus('L|id|0|0|ERROR\n'));
      return const Pass();
    })
    // ─── 6-Class SHA-512 Resilience Showcase ───────────────────────────────
    ..add('resilience/class_1_counter_wraparound_past_61_bits', (ctx) {
      final lowOverflow = BigInt.parse('2000000000000001', radix: 16);
      final encoded = encodeBitLength(BigInt.zero, lowOverflow);
      expect(_formatHex(encoded)).toEqual('00000000000000010000000000000008');

      final encodedHigh = encodeBitLength(BigInt.one, BigInt.zero);
      expect(
        _formatHex(encodedHigh),
      ).toEqual('00000000000000080000000000000000');
      return const Pass();
    })
    ..add('resilience/class_2_fips_overflow_failure_atomicity', (ctx) {
      final hasher = Sha512Hasher();
      hasher.update([1, 2, 3]);
      final hexBefore = hasher.hexDigest();

      _expectThrows<Sha512Exception>(
        () => encodeBitLength(
          BigInt.parse('2000000000000000', radix: 16),
          BigInt.zero,
        ),
      );

      expect(hasher.hexDigest()).toEqual(hexBefore);
      hasher.update([4, 5, 6]);
      expect(hasher.hexDigest()).not.toEqual(hexBefore);

      final carryHasher = Sha512Hasher();
      setHasherByteCountersForTesting(
        carryHasher,
        BigInt.zero,
        BigInt.parse('FFFFFFFFFFFFFFFE', radix: 16),
      );
      carryHasher.update([1, 2, 3]);
      expect(carryHasher.hexDigest().isNotEmpty).toBeTruthy();

      final overflowHasher = Sha512Hasher();
      overflowHasher.update([9, 8, 7]);
      setHasherByteCountersForTesting(
        overflowHasher,
        BigInt.parse('1FFFFFFFFFFFFFFF', radix: 16),
        BigInt.parse('FFFFFFFFFFFFFFFF', radix: 16),
      );
      final snap = overflowHasher.hexDigest();

      _expectThrows<Sha512Exception>(() => overflowHasher.update([1]));
      expect(overflowHasher.hexDigest()).toEqual(snap);
      return const Pass();
    })
    ..add('resilience/class_3_padding_boundary_splits', (ctx) {
      const boundaries = [111, 112, 127, 128, 129, 239, 240, 255, 256, 257];
      for (final len in boundaries) {
        final data = Uint8List(len);
        for (var i = 0; i < len; i++) {
          data[i] = (i * 31 + 7) & 0xFF;
        }
        final oneShot = sha512Hex(data);

        final hasher = Sha512Hasher();
        var offset = 0;
        final step = max(1, len ~/ 3);
        while (offset < len) {
          final end = min(len, offset + step);
          hasher.update(data.sublist(offset, end));
          offset = end;
        }
        expect(hasher.hexDigest()).toEqual(oneShot);
      }
      return const Pass();
    })
    ..add(
      'resilience/class_4_buffer_aliasing_continuation_and_cloneHasher',
      (ctx) {
        final input = Uint8List.fromList([10, 20, 30, 40]);
        final hasher = Sha512Hasher();
        hasher.update(input);

        input[0] = 99;
        final snapshot1 = hasher.hexDigest();

        hasher.update([50, 60]);
        final snapshot2 = hasher.hexDigest();
        expect(snapshot1).not.toEqual(snapshot2);

        final copy = hasher.copy();
        expect(copy.hexDigest()).toEqual(snapshot2);

        final clone = hasher.cloneHasher();
        expect(clone.hexDigest()).toEqual(snapshot2);

        copy.update([70]);
        expect(hasher.hexDigest()).not.toEqual(copy.hexDigest());
        expect(hasher.hexDigest()).toEqual(clone.hexDigest());
        return const Pass();
      },
    )
    ..add(
      'resilience/class_5_fail_closed_on_invalid_bytes_and_indices',
      (ctx) {
        final hasher = Sha512Hasher();
        hasher.update([1, 2, 3]);
        final snapBefore = hasher.hexDigest();

        _expectThrows<Sha512Exception>(() => hasher.update([4, 5, 256]));
        expect(hasher.hexDigest()).toEqual(snapBefore);

        _expectThrows<Sha512Exception>(() => hasher.update([1, 2, -1]));
        expect(hasher.hexDigest()).toEqual(snapBefore);

        _expectThrows<RangeError>(() => hasher.update([1, 2], -1, 1));
        _expectThrows<RangeError>(() => hasher.update([1, 2], 5, 1));
        _expectThrows<RangeError>(() => hasher.update([1, 2], 0, 10));
        _expectThrows<RangeError>(
          () => hasher.update([1, 2, 3, 4], 1, 0x7FFFFFFFFFFFFFFF),
        );
        expect(hasher.hexDigest()).toEqual(snapBefore);
        return const Pass();
      },
    )
    ..add('resilience/class_6_payload_blind_error_diagnostics', (ctx) {
      try {
        encodeBitLength(
          BigInt.parse('E000000000000000', radix: 16),
          BigInt.zero,
        );
        _fail('Expected Sha512Exception');
      } on Sha512Exception catch (e) {
        expect(e.code).toEqual(Sha512ErrorCode.messageTooLong);
        expect(e.message).toEqual(Sha512Messages.errMessageTooLong);
        expect(e.message.contains('E000')).toBeFalsy();
        expect(e.toString()).toEqual(Sha512Messages.errMessageTooLong);
      }

      for (final code in Sha512ErrorCode.values) {
        expect(Sha512Messages.messageFor(code).isNotEmpty).toBeTruthy();
      }
      expect(
        Sha512Messages.messageFor(null),
      ).toEqual(Sha512Messages.errUnknown);
      return const Pass();
    })
    // ─── Deterministic PRNG Property Tests and Fuzzing ─────────────────────
    ..add('property/multi_chunk_streaming_equivalence_vs_one_shot', (ctx) {
      final rng = Random(0x5EED512);
      const lengths = [0, 1, 16, 64, 127, 128, 129, 256, 1000, 4096];

      for (final len in lengths) {
        final data = Uint8List(len);
        for (var i = 0; i < len; i++) {
          data[i] = rng.nextInt(256);
        }
        final expected = sha512Hex(data);

        final hasher = Sha512Hasher();
        var offset = 0;
        while (offset < len) {
          final chunkSize = min(len - offset, rng.nextInt(64) + 1);
          hasher.update(data, offset, chunkSize);
          offset += chunkSize;
        }
        expect(hasher.hexDigest()).toEqual(expected);
      }
      return const Pass();
    })
    ..add('fuzz/10000_iteration_deterministic_prng_chunk_plan_fuzz_loop', (
      ctx,
    ) {
      final rng = Random(0xDEADBEEF512);

      for (var iter = 0; iter < 10000; iter++) {
        final len = rng.nextInt(300);
        final data = Uint8List(len);
        for (var i = 0; i < len; i++) {
          data[i] = rng.nextInt(256);
        }
        final expected = sha512Hex(data);

        final hasher = Sha512Hasher();
        var offset = 0;
        while (offset < len) {
          final chunkSize = min(len - offset, rng.nextInt(50) + 1);
          hasher.update(data, offset, chunkSize);
          offset += chunkSize;
        }
        expect(hasher.hexDigest()).toEqual(expected);
      }
      return const Pass();
    })
    ..add('property/hasher_reset_and_empty_update_branches', (ctx) {
      final hasher = Sha512Hasher();
      hasher.update([1, 2, 3]);
      hasher.update([4, 5, 6], 0, 0);
      final hexWithData = hasher.hexDigest();
      expect(hexWithData).toEqual(sha512Hex([1, 2, 3]));

      hasher.reset();
      expect(hasher.hexDigest()).toEqual(sha512Hex([]));
      return const Pass();
    })
    ..add('property/word64_operators_equality_and_hashCode_coverage', (ctx) {
      const w1 = Word64(0x12345678, 0x9ABCDEF0);
      const w2 = Word64(0x12345678, 0x9ABCDEF0);
      const w3 = Word64(0, 1);

      expect(w1 == w2).toBeTruthy();
      expect(w1 == w3).toBeFalsy();
      expect(w1.hashCode).toEqual(w2.hashCode);

      expect(w1.shr(0) == w1).toBeTruthy();
      expect(w1.shr(32) == const Word64(0, 0x12345678)).toBeTruthy();
      expect(w1.shr(40) == const Word64(0, 0x00123456)).toBeTruthy();

      expect(w1.rotr(0) == w1).toBeTruthy();
      expect(w1.rotr(32) == const Word64(0x9ABCDEF0, 0x12345678)).toBeTruthy();
      expect(w1.rotr(40).hi != 0).toBeTruthy();

      final sum = w1 + w3;
      expect(sum.lo).toEqual(0x9ABCDEF1);
      final xorVal = w1 ^ w1;
      expect(xorVal == Word64.zero).toBeTruthy();
      final andVal = w1 & Word64.zero;
      expect(andVal == Word64.zero).toBeTruthy();
      final orVal = w1 | Word64.zero;
      expect(orVal == w1).toBeTruthy();
      final notVal = ~Word64.zero;
      expect(notVal == const Word64(0xFFFFFFFF, 0xFFFFFFFF)).toBeTruthy();
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
