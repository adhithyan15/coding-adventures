/// Reference mirrors and edge census for `coding_adventures_dsmr_p1`.
///
/// The `ref/` group transcribes the seven Rust `#[test]`s one by one
/// (same bodies, same mutations, same assertions). The remaining groups pin
/// the gate order, every error message byte-for-byte, every OBIS allowlist
/// entry, every boundary the validators enforce, and the value semantics of
/// the telegram and error types.
library;

import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_dsmr_p1/dsmr_p1.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// Mirrors the Rust test helper: appends `!`, the CRC-16/ARC of the head,
/// and CRLF.
List<int> frame(String body) {
  final bytes = <int>[...utf8.encode(body), 0x21];
  final sum = crc16(bytes).toRadixString(16).toUpperCase().padLeft(4, '0');
  return [...bytes, ...utf8.encode(sum), 0x0d, 0x0a];
}

/// The exact body the Rust suite builds its telegrams from.
String body() => '/ISK5\\2MT382-1000\r\n'
    '\r\n'
    '1-3:0.2.8(50)\r\n'
    '0-0:1.0.0(101209113020W)\r\n'
    '0-0:96.1.1(4B384547303034303436333935353037)\r\n'
    '1-0:1.8.1(123456.789*kWh)\r\n'
    '1-0:1.8.2(123456.790*kWh)\r\n'
    '1-0:2.8.1(000001.001*kWh)\r\n'
    '1-0:2.8.2(000002.002*kWh)\r\n'
    '0-0:96.14.0(0002)\r\n'
    '1-0:1.7.0(01.193*kW)\r\n'
    '1-0:2.7.0(00.000*kW)\r\n'
    '0-0:96.7.21(00004)\r\n'
    '1-0:32.7.0(220.1*V)\r\n'
    '1-0:31.7.0(001*A)\r\n'
    '0-1:24.2.1(101209112500W)(12785.123*m3)\r\n';

/// Throws unless [fn] raises the [DsmrP1Error] equal to [want].
void expectError(void Function() fn, DsmrP1Error want) {
  try {
    fn();
  } on DsmrP1Error catch (e) {
    expect(e == want).toBeTruthy();
    expect(e.hashCode == want.hashCode).toBeTruthy();
    return;
  }
  throw StateError('expected $want, parsed cleanly');
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('ref/parses-fixed-telemetry-and-ignores-unknown', (_) {
      final telegram = parseTelegram(frame(body()));
      expect(telegram.version).toEqual('50');
      expect(telegram.electricityImportTariff1Kwh).toEqual(123456.789);
      expect(telegram.phaseVoltageV[0]).toEqual(220.1);
      expect(telegram.phaseVoltageV[1]).toBeNull();
      expect(telegram.phaseVoltageV[2]).toBeNull();
      expect(telegram.phaseCurrentA[0]).toEqual(1.0);
      expect(telegram.phaseCurrentA[1]).toBeNull();
      expect(telegram.phaseCurrentA[2]).toBeNull();
      expect(telegram.gas!.cubicMetres).toEqual(12785.123);
      return const Pass();
    })
    ..add('ref/rejects-checksum-mismatch', (_) {
      final tampered = frame(body());
      tampered[12] ^= 1;
      expect(() => parseTelegram(tampered)).toThrow(ChecksumMismatch);
      return const Pass();
    })
    ..add('ref/rejects-duplicate-allowlisted-field', (_) {
      final duplicated = body().replaceFirst(
        '1-0:1.7.0(01.193*kW)\r\n',
        '1-0:1.7.0(01.193*kW)\r\n1-0:1.7.0(01.194*kW)\r\n',
      );
      expectError(
        () => parseTelegram(frame(duplicated)),
        const DuplicateField('import_power'),
      );
      return const Pass();
    })
    ..add('ref/rejects-wrong-unit-and-unsupported-version', (_) {
      final wrongUnit = body().replaceFirst('01.193*kW', '01.193*W');
      expectError(
        () => parseTelegram(frame(wrongUnit)),
        const WrongUnit(field: 'import_power', unit: 'W'),
      );
      final oldVersion = body().replaceFirst('0.2.8(50)', '0.2.8(42)');
      expectError(
        () => parseTelegram(frame(oldVersion)),
        const InvalidField(field: 'version', value: '42'),
      );
      return const Pass();
    })
    ..add('ref/rejects-lf-only-and-oversized', (_) {
      final lfOnly = frame(body().replaceAll('\r\n', '\n'));
      expectError(() => parseTelegram(lfOnly), const InvalidLineEnding());
      expectError(
        () => parseTelegramWithLimit(frame(body()), 32),
        const TooLarge(32),
      );
      return const Pass();
    })
    ..add('ref/rejects-control-bytes-and-malformed-groups', (_) {
      final control = body().replaceFirst('00004', '00\t04');
      expectError(() => parseTelegram(frame(control)), const NonAscii());
      final malformed = body()
          .replaceFirst('0-0:96.7.21(00004)', '0-0:96.7.21(00004)(broken');
      expect(() => parseTelegram(frame(malformed))).toThrow(InvalidLine);
      return const Pass();
    })
    ..add('ref/matches-standard-crc-polynomial-example', (_) {
      expect(crc16(utf8.encode('123456789'))).toEqual(0xbb3d);
      expect(crc16([])).toEqual(0);
      return const Pass();
    })
    ..add('gates/empty-beats-everything', (_) {
      expectError(() => parseTelegram([]), const Empty());
      expectError(() => parseTelegramWithLimit([], 0), const Empty());
      return const Pass();
    })
    ..add('gates/size-beats-ascii', (_) {
      final bytes = [...frame(body()), 0x00]; // oversized AND non-ASCII
      expectError(
        () => parseTelegramWithLimit(bytes, bytes.length - 1),
        TooLarge(bytes.length - 1),
      );
      return const Pass();
    })
    ..add('gates/ascii-beats-line-endings', (_) {
      // Bare LF plus a control byte: NonAscii wins over InvalidLineEnding.
      final bytes = frame('!\r\n breakfast\x07\n');
      expectError(() => parseTelegram(bytes), const NonAscii());
      return const Pass();
    })
    ..add('gates/line-endings-beat-terminator', (_) {
      expectError(
        () => parseTelegram(utf8.encode('no terminator\nhere')),
        const InvalidLineEnding(),
      );
      expectError(
        () => parseTelegram(utf8.encode('lone carriage\r!ABCD\r\n')),
        const InvalidLineEnding(),
      );
      return const Pass();
    })
    ..add('gates/terminator-beats-checksum-text', (_) {
      // `!` too far from the end: terminator gate fires first.
      expectError(
        () => parseTelegram(utf8.encode('/AB\r\n\r\n!ZZZZ\r\ntrailing\r\n')),
        const InvalidTerminator(),
      );
      expectError(
        () => parseTelegram(utf8.encode('/AB\r\n\r\nno-bang-here\r\n')),
        const InvalidTerminator(),
      );
      expectError(
        () => parseTelegram(utf8.encode('/AB\r\n\r\n!ABCD')),
        const InvalidTerminator(),
      );
      return const Pass();
    })
    ..add('gates/checksum-text-beats-checksum-value', (_) {
      final bytes = utf8.encode('/ABCD\r\n\r\n!ZZZZ\r\n');
      expectError(() => parseTelegram(bytes), const InvalidChecksumText());
      return const Pass();
    })
    ..add('gates/lowercase-checksum-text-parses', (_) {
      final bytes = frame(body());
      final text = latin1.decode(bytes);
      // The body checksum has hex letters; lowercase the transmitted span.
      final bang = text.lastIndexOf('!');
      final lowered =
          '${text.substring(0, bang + 1)}${text.substring(bang + 1, bang + 5).toLowerCase()}${text.substring(bang + 5)}';
      final telegram = parseTelegram(latin1.encode(lowered));
      expect(telegram.version).toEqual('50');
      return const Pass();
    })
    ..add('gates/checksum-value-beats-header', (_) {
      // Bad checksum AND bad header: mismatch wins.
      final bytes = frame('junk-header\r\nno-blank\r\n');
      bytes[0] ^= 1;
      expect(() => parseTelegram(bytes)).toThrow(ChecksumMismatch);
      return const Pass();
    })
    ..add('framing/bang-inside-data-uses-last-index', (_) {
      final withBang = body().replaceFirst(
        '1-3:0.2.8(50)\r\n',
        '9-9:9.9.9(shout!)\r\n1-3:0.2.8(50)\r\n',
      );
      final telegram = parseTelegram(frame(withBang));
      expect(telegram.version).toEqual('50');
      return const Pass();
    })
    ..add('framing/exact-limit-parses-one-over-fails', (_) {
      final bytes = frame(body());
      expect(parseTelegramWithLimit(bytes, bytes.length).version).toEqual('50');
      expectError(
        () => parseTelegramWithLimit(bytes, bytes.length - 1),
        TooLarge(bytes.length - 1),
      );
      return const Pass();
    })
    ..add('framing/default-limit-is-8kib', (_) {
      expect(defaultMaxTelegramBytes).toEqual(8192);
      // Pad a valid frame past 8 KiB with ignored lines.
      final padding =
          List.filled(400, '9-9:9.9.9(padding-padding-padding)\r\n').join();
      final big = frame(
          '/ISK5\\2MT382-1000\r\n\r\n${body().split('\r\n').skip(2).join('\r\n')}$padding');
      expect(big.length > 8192).toBeTruthy();
      expectError(() => parseTelegram(big), const TooLarge(8192));
      expect(parseTelegramWithLimit(big, big.length).version).toEqual('50');
      return const Pass();
    })
    ..add('framing/single-trailing-blank-tolerated-inner-blank-rejected', (_) {
      // frame() already ends the body with CRLF before `!`: tolerated.
      expect(parseTelegram(frame(body())).version).toEqual('50');
      // A doubled blank line inside the data span is an empty data line.
      final inner = body().replaceFirst(
        '0-0:96.14.0(0002)\r\n',
        '0-0:96.14.0(0002)\r\n\r\n',
      );
      expectError(
        () => parseTelegram(frame(inner)),
        const InvalidLine(''),
      );
      return const Pass();
    })
    ..add('header/missing-slash-and-missing-blank-rejected', (_) {
      final noSlash = body().replaceFirst('/ISK5', ' ISK5');
      expectError(() => parseTelegram(frame(noSlash)), const InvalidHeader());
      final noBlank = body().replaceFirst('\r\n\r\n1-3', '\r\n1-3');
      expectError(() => parseTelegram(frame(noBlank)), const InvalidHeader());
      expectError(
        () => parseTelegram(frame('/AB\r\n')),
        const InvalidHeader(),
      );
      return const Pass();
    })
    ..add('header/length-bounds-5-to-96', (_) {
      List<int> withHeader(String header) =>
          frame('$header\r\n\r\n${body().split('\r\n').skip(2).join('\r\n')}');
      expectError(
        () => parseTelegram(withHeader('/ABC')),
        const InvalidHeader(),
      );
      expect(parseTelegram(withHeader('/ABCD')).version).toEqual('50');
      final h96 = '/${'A' * 95}';
      expect(h96.length).toEqual(96);
      expect(parseTelegram(withHeader(h96)).header).toEqual('A' * 95);
      expectError(
        () => parseTelegram(withHeader('/${'A' * 96}')),
        const InvalidHeader(),
      );
      return const Pass();
    })
    ..add('text/version-pins-50', (_) {
      for (final bad in ['42', '5', '500', '5a']) {
        final mutated = body().replaceFirst('0.2.8(50)', '0.2.8($bad)');
        expectError(
          () => parseTelegram(frame(mutated)),
          InvalidField(field: 'version', value: bad),
        );
      }
      return const Pass();
    })
    ..add('text/timestamp-shape-12-digits-plus-s-or-w', (_) {
      for (final good in ['101209113020W', '991231235959S']) {
        final mutated =
            body().replaceFirst('1.0.0(101209113020W)', '1.0.0($good)');
        expect(parseTelegram(frame(mutated)).timestamp).toEqual(good);
      }
      for (final bad in [
        '101209113020X',
        '101209113020',
        '101209113020WW',
        '10120911302W',
        'A01209113020W',
        '10120911302 W',
      ]) {
        final mutated =
            body().replaceFirst('1.0.0(101209113020W)', '1.0.0($bad)');
        expectError(
          () => parseTelegram(frame(mutated)),
          InvalidField(field: 'timestamp', value: bad),
        );
      }
      return const Pass();
    })
    ..add('text/equipment-id-even-hex-up-to-96', (_) {
      for (final good in ['00', 'abcdef0123456789', 'A' * 96]) {
        final mutated = body().replaceFirst(
          '96.1.1(4B384547303034303436333935353037)',
          '96.1.1($good)',
        );
        expect(parseTelegram(frame(mutated)).equipmentId).toEqual(good);
      }
      for (final bad in ['0', 'ABC', 'ZZ', 'A' * 98, 'ab cd']) {
        final mutated = body().replaceFirst(
          '96.1.1(4B384547303034303436333935353037)',
          '96.1.1($bad)',
        );
        expectError(
          () => parseTelegram(frame(mutated)),
          InvalidField(field: 'equipment_id', value: bad),
        );
      }
      // An empty group never reaches the validator: it is not a group.
      final empty = body().replaceFirst(
        '96.1.1(4B384547303034303436333935353037)',
        '96.1.1()',
      );
      expect(() => parseTelegram(frame(empty))).toThrow(InvalidLine);
      return const Pass();
    })
    ..add('text/tariff-is-4-digits', (_) {
      final mutated = body().replaceFirst('96.14.0(0002)', '96.14.0(1234)');
      expect(parseTelegram(frame(mutated)).activeTariff).toEqual('1234');
      for (final bad in ['002', '00002', '00a2', ' 002', '']) {
        final badBody = body().replaceFirst('96.14.0(0002)', '96.14.0($bad)');
        if (bad.isEmpty) {
          expect(() => parseTelegram(frame(badBody))).toThrow(InvalidLine);
        } else {
          expectError(
            () => parseTelegram(frame(badBody)),
            InvalidField(field: 'active_tariff', value: bad),
          );
        }
      }
      return const Pass();
    })
    ..add('numbers/each-field-pins-its-unit', (_) {
      // (obis, field, original value, wrong unit probe)
      const probes = [
        ('1-0:1.8.1', 'import_tariff_1', '123456.789*kWh', 'kW'),
        ('1-0:1.8.2', 'import_tariff_2', '123456.790*kWh', 'Wh'),
        ('1-0:2.8.1', 'export_tariff_1', '000001.001*kWh', 'kwh'),
        ('1-0:2.8.2', 'export_tariff_2', '000002.002*kWh', ''),
        ('1-0:1.7.0', 'import_power', '01.193*kW', 'W'),
        ('1-0:2.7.0', 'export_power', '00.000*kW', 'kWh'),
        ('1-0:32.7.0', 'voltage_l1', '220.1*V', 'A'),
        ('1-0:31.7.0', 'current_l1', '001*A', 'V'),
      ];
      for (final (obis, field, original, unit) in probes) {
        final number = original.split('*')[0];
        final mutated = body().replaceFirst(original, '$number*$unit');
        expectError(
          () => parseTelegram(frame(mutated)),
          WrongUnit(field: field, unit: unit),
        );
        // Sanity: the OBIS replacement actually happened.
        expect(mutated.contains('$obis($number*$unit)')).toBeTruthy();
      }
      return const Pass();
    })
    ..add('numbers/negative-nonfinite-and-malformed-rejected', (_) {
      for (final bad in ['-1.5', '-0.001', 'inf', '-inf', 'NaN', '1e999']) {
        final mutated = body().replaceFirst('01.193*kW', '$bad*kW');
        expectError(
          () => parseTelegram(frame(mutated)),
          InvalidField(field: 'import_power', value: bad),
        );
      }
      for (final bad in ['abc', '1.2.3', '', ' 1.5', '1,5', '0x10']) {
        final mutated = body().replaceFirst('01.193*kW', '$bad*kW');
        expectError(
          () => parseTelegram(frame(mutated)),
          InvalidField(field: 'import_power', value: bad),
        );
      }
      // No `*` at all: the whole group is the "value".
      final noStar = body().replaceFirst('01.193*kW', '01.193');
      expectError(
        () => parseTelegram(frame(noStar)),
        const InvalidField(field: 'import_power', value: '01.193'),
      );
      // First `*` splits: `1*2*kW` has number `1`, unit `2*kW`.
      final twoStars = body().replaceFirst('01.193*kW', '1*2*kW');
      expectError(
        () => parseTelegram(frame(twoStars)),
        const WrongUnit(field: 'import_power', unit: '2*kW'),
      );
      return const Pass();
    })
    ..add('numbers/all-twelve-phase-slots-decode', (_) {
      const slots = [
        ('1-0:32.7.0', 'V', 0, 'v'),
        ('1-0:52.7.0', 'V', 1, 'v'),
        ('1-0:72.7.0', 'V', 2, 'v'),
        ('1-0:31.7.0', 'A', 0, 'a'),
        ('1-0:51.7.0', 'A', 1, 'a'),
        ('1-0:71.7.0', 'A', 2, 'a'),
        ('1-0:21.7.0', 'kW', 0, 'pi'),
        ('1-0:41.7.0', 'kW', 1, 'pi'),
        ('1-0:61.7.0', 'kW', 2, 'pi'),
        ('1-0:22.7.0', 'kW', 0, 'pe'),
        ('1-0:42.7.0', 'kW', 1, 'pe'),
        ('1-0:62.7.0', 'kW', 2, 'pe'),
      ];
      var extended = body();
      for (var i = 0; i < slots.length; i++) {
        final (obis, unit, _, _) = slots[i];
        if (extended.contains('$obis(')) continue; // body already has L1 V/A
        extended = extended.replaceFirst(
          '0-1:24.2.1',
          '$obis(${(i + 1) * 10}.5*$unit)\r\n0-1:24.2.1',
        );
      }
      final telegram = parseTelegram(frame(extended));
      List<double?> listFor(String kind) => switch (kind) {
            'v' => telegram.phaseVoltageV,
            'a' => telegram.phaseCurrentA,
            'pi' => telegram.phaseImportKw,
            _ => telegram.phaseExportKw,
          };
      for (var i = 0; i < slots.length; i++) {
        final (obis, _, index, kind) = slots[i];
        final list = listFor(kind);
        if (obis == '1-0:32.7.0') {
          expect(list[index]).toEqual(220.1);
        } else if (obis == '1-0:31.7.0') {
          expect(list[index]).toEqual(1.0);
        } else {
          expect(list[index]).toEqual((i + 1) * 10 + 0.5);
        }
      }
      return const Pass();
    })
    ..add('gas/channels-0-to-9-parse-others-ignored', (_) {
      for (var channel = 0; channel <= 9; channel++) {
        final mutated = body().replaceFirst(
          '0-1:24.2.1(101209112500W)(12785.123*m3)',
          '0-$channel:24.2.1(101209112500W)(12785.125*m3)',
        );
        final telegram = parseTelegram(frame(mutated));
        expect(telegram.gas!.cubicMetres).toEqual(12785.125);
        expect(telegram.gas!.timestamp).toEqual('101209112500W');
      }
      // Multi-digit channels are not gas readings: ignored, gas stays null.
      final multi = body().replaceFirst('0-1:24.2.1', '0-12:24.2.1');
      expect(parseTelegram(frame(multi)).gas).toBeNull();
      final emptyChannel = body().replaceFirst('0-1:24.2.1', '0-:24.2.1');
      expect(parseTelegram(frame(emptyChannel)).gas).toBeNull();
      return const Pass();
    })
    ..add('gas/malformed-readings-rejected', (_) {
      // Bad timestamp shape.
      final badTs = body().replaceFirst('112500W)(', '112500X)(');
      expect(() => parseTelegram(frame(badTs))).toThrow(InvalidField);
      // Single group instead of two.
      final oneGroup = body().replaceFirst(
        '0-1:24.2.1(101209112500W)(12785.123*m3)',
        '0-1:24.2.1(12785.123*m3)',
      );
      expectError(
        () => parseTelegram(frame(oneGroup)),
        const InvalidField(field: 'gas', value: '(12785.123*m3)'),
      );
      // Wrong unit.
      final badUnit = body().replaceFirst('12785.123*m3', '12785.123*kWh');
      expectError(
        () => parseTelegram(frame(badUnit)),
        const WrongUnit(field: 'gas', unit: 'kWh'),
      );
      // Negative volume.
      final negative = body().replaceFirst('12785.123*m3', '-1.5*m3');
      expect(() => parseTelegram(frame(negative))).toThrow(InvalidField);
      // Second group without `*`: no unit to split.
      final noStar = body().replaceFirst(
        '0-1:24.2.1(101209112500W)(12785.123*m3)',
        '0-1:24.2.1(101209112500W)(12785.123)',
      );
      expectError(
        () => parseTelegram(frame(noStar)),
        const InvalidField(field: 'gas', value: '(101209112500W)(12785.123)'),
      );
      // A second gas line on another channel is still a duplicate.
      final twoGas = body().replaceFirst(
        '0-1:24.2.1(101209112500W)(12785.123*m3)',
        '0-1:24.2.1(101209112500W)(12785.123*m3)\r\n'
            '0-2:24.2.1(101209112500W)(1.5*m3)',
      );
      expectError(
        () => parseTelegram(frame(twoGas)),
        const DuplicateField('gas'),
      );
      return const Pass();
    })
    ..add('dup-missing/every-required-field-is-required', (_) {
      // (line prefix in body(), MissingField name)
      const required = [
        ('1-3:0.2.8', 'version'),
        ('0-0:1.0.0', 'timestamp'),
        ('0-0:96.1.1', 'equipment_id'),
        ('1-0:1.8.1', 'import_tariff_1'),
        ('1-0:1.8.2', 'import_tariff_2'),
        ('1-0:2.8.1', 'export_tariff_1'),
        ('1-0:2.8.2', 'export_tariff_2'),
        ('0-0:96.14.0', 'active_tariff'),
        ('1-0:1.7.0', 'import_power'),
        ('1-0:2.7.0', 'export_power'),
      ];
      for (final (prefix, field) in required) {
        final lines = body()
            .split('\r\n')
            .where((l) => !l.startsWith(prefix))
            .join('\r\n');
        expect(lines.length < body().length).toBeTruthy();
        expectError(
          () => parseTelegram(frame(lines)),
          MissingField(field),
        );
      }
      return const Pass();
    })
    ..add('dup-missing/unknown-obis-duplicates-are-ignored', (_) {
      final doubled = body().replaceFirst(
        '0-0:96.7.21(00004)\r\n',
        '0-0:96.7.21(00004)\r\n0-0:96.7.21(00005)\r\n',
      );
      expect(parseTelegram(frame(doubled)).version).toEqual('50');
      // Unknown lines may even repeat allowlisted-looking shapes.
      final exotic = body().replaceFirst(
        '0-0:96.7.21(00004)\r\n',
        '0-0:96.7.21(00004)\r\n9-9:9.9.9(anything here!)\r\n',
      );
      expect(parseTelegram(frame(exotic)).version).toEqual('50');
      return const Pass();
    })
    ..add('lines/obis-and-group-shapes', (_) {
      // No paren at all.
      final noParen = body().replaceFirst(
        '0-0:96.7.21(00004)\r\n',
        '0-0:96.7.21-00004\r\n',
      );
      expect(() => parseTelegram(frame(noParen))).toThrow(InvalidLine);
      // Paren first: empty OBIS.
      final emptyObis = body().replaceFirst(
        '0-0:96.7.21(00004)\r\n',
        '(00004)\r\n',
      );
      expect(() => parseTelegram(frame(emptyObis))).toThrow(InvalidLine);
      // Illegal OBIS characters.
      final badObis = body().replaceFirst(
        '0-0:96.7.21(00004)\r\n',
        '0-0:96.7.21!(00004)\r\n',
      );
      expect(() => parseTelegram(frame(badObis))).toThrow(InvalidLine);
      // Unclosed group also breaks the trailing-`)` rule.
      final unclosed = body().replaceFirst(
        '0-0:96.7.21(00004)\r\n',
        '0-0:96.7.21(00004\r\n',
      );
      expect(() => parseTelegram(frame(unclosed))).toThrow(InvalidLine);
      // Nested parens leave a dangling `)`.
      final nested = body().replaceFirst(
        '0-0:96.7.21(00004)\r\n',
        '0-0:96.7.21((00)04)\r\n',
      );
      expect(() => parseTelegram(frame(nested))).toThrow(InvalidLine);
      // Trailing garbage after the last group.
      final trailing = body().replaceFirst(
        '0-0:96.7.21(00004)\r\n',
        '0-0:96.7.21(00004)x\r\n',
      );
      expect(() => parseTelegram(frame(trailing))).toThrow(InvalidLine);
      // Two groups on a single-group field.
      final twoGroups = body().replaceFirst(
        '0-0:96.14.0(0002)\r\n',
        '0-0:96.14.0(0002)(0003)\r\n',
      );
      expect(() => parseTelegram(frame(twoGroups))).toThrow(InvalidLine);
      return const Pass();
    })
    ..add('values/error-messages-are-byte-exact', (_) {
      const cases = [
        (Empty(), 'Empty', 'DSMR P1 telegram is empty'),
        (TooLarge(32), 'TooLarge', 'DSMR P1 telegram exceeds 32 bytes'),
        (
          NonAscii(),
          'NonAscii',
          'DSMR P1 telegram must contain ASCII bytes only'
        ),
        (
          InvalidLineEnding(),
          'InvalidLineEnding',
          'DSMR P1 telegram must use CRLF line endings'
        ),
        (
          InvalidHeader(),
          'InvalidHeader',
          'DSMR P1 telegram has an invalid header'
        ),
        (
          InvalidTerminator(),
          'InvalidTerminator',
          'DSMR P1 telegram has an invalid terminator'
        ),
        (
          InvalidChecksumText(),
          'InvalidChecksumText',
          'DSMR P1 checksum must be four hexadecimal characters'
        ),
        (
          ChecksumMismatch(expected: 0xbb3d, actual: 0xb),
          'ChecksumMismatch',
          'DSMR P1 checksum mismatch: expected BB3D, got 000B'
        ),
        (
          InvalidLine('0-0:9(1)'),
          'InvalidLine',
          'invalid DSMR P1 data line `0-0:9(1)`'
        ),
        (
          DuplicateField('gas'),
          'DuplicateField',
          'duplicate DSMR P1 field `gas`'
        ),
        (
          MissingField('version'),
          'MissingField',
          'DSMR P1 telegram is missing `version`'
        ),
        (
          InvalidField(field: 'version', value: '42'),
          'InvalidField',
          'invalid DSMR P1 version value `42`'
        ),
        (
          WrongUnit(field: 'gas', unit: 'kWh'),
          'WrongUnit',
          'DSMR P1 gas has unexpected unit `kWh`'
        ),
      ];
      for (final (error, name, message) in cases) {
        expect(error.debugName).toEqual(name);
        expect(error.toString()).toEqual(message);
      }
      return const Pass();
    })
    ..add('values/error-equality-and-hash', (_) {
      // Equal instances compare equal and hash equal.
      expect(const Empty() == const Empty()).toBeTruthy();
      expect(
        const TooLarge(7) == const TooLarge(7) &&
            const TooLarge(7).hashCode == const TooLarge(7).hashCode,
      ).toBeTruthy();
      expect(
        const ChecksumMismatch(expected: 1, actual: 2) ==
            const ChecksumMismatch(expected: 1, actual: 2),
      ).toBeTruthy();
      expect(
        const ChecksumMismatch(expected: 1, actual: 2).hashCode ==
            const ChecksumMismatch(expected: 1, actual: 2).hashCode,
      ).toBeTruthy();
      expect(
        const InvalidLine('x') == const InvalidLine('x') &&
            const InvalidLine('x').hashCode == const InvalidLine('x').hashCode,
      ).toBeTruthy();
      // Unequal payloads compare unequal, across every payload carrier.
      expect(const TooLarge(7) == const TooLarge(8)).toBeFalsy();
      expect(
        const ChecksumMismatch(expected: 1, actual: 2) ==
            const ChecksumMismatch(expected: 1, actual: 3),
      ).toBeFalsy();
      expect(const InvalidLine('x') == const InvalidLine('y')).toBeFalsy();
      expect(
        const DuplicateField('a') == const DuplicateField('b'),
      ).toBeFalsy();
      expect(const MissingField('a') == const MissingField('b')).toBeFalsy();
      expect(
        const InvalidField(field: 'a', value: '1') ==
            const InvalidField(field: 'a', value: '2'),
      ).toBeFalsy();
      expect(
        const WrongUnit(field: 'a', unit: 'V') ==
            const WrongUnit(field: 'a', unit: 'A'),
      ).toBeFalsy();
      // Distinct variants never compare equal.
      expect(const Empty() == const NonAscii()).toBeFalsy();
      expect(const Empty() == 'DSMR P1 telegram is empty').toBeFalsy();
      return const Pass();
    })
    ..add('values/telegram-and-gas-value-semantics', (_) {
      final first = parseTelegram(frame(body()));
      final second = parseTelegram(frame(body()));
      expect(first == second).toBeTruthy();
      expect(first.hashCode == second.hashCode).toBeTruthy();
      expect(first.toString()).toEqual(
        'DsmrP1Telegram(ISK5\\2MT382-1000 @ 101209113020W)',
      );
      expect(first.gas.toString()).toEqual(
        'DsmrGasReading(101209112500W 12785.123 m3)',
      );
      // Inequality witnesses: header, a tally, a phase slot, gas presence.
      final noGas = body().replaceFirst(
        '0-1:24.2.1(101209112500W)(12785.123*m3)\r\n',
        '',
      );
      final withoutGas = parseTelegram(frame(noGas));
      expect(first == withoutGas).toBeFalsy();
      expect(withoutGas.gas).toBeNull();
      final otherTally = body().replaceFirst('123456.789', '123456.788');
      expect(first == parseTelegram(frame(otherTally))).toBeFalsy();
      final otherHeader = body().replaceFirst('/ISK5', '/ISK6');
      final headed = parseTelegram(frame(otherHeader));
      expect(first == headed).toBeFalsy();
      expect(headed.header).toEqual('ISK6\\2MT382-1000');
      expect(first == 'not a telegram').toBeFalsy();
      return const Pass();
    })
    ..add('values/phase-list-equality-edges', (_) {
      DsmrP1Telegram build(List<double?> voltage) => DsmrP1Telegram(
            header: 'H',
            version: '50',
            timestamp: '101209113020W',
            equipmentId: '00',
            electricityImportTariff1Kwh: 1.0,
            electricityImportTariff2Kwh: 2.0,
            electricityExportTariff1Kwh: 3.0,
            electricityExportTariff2Kwh: 4.0,
            activeTariff: '0001',
            electricityImportKw: 5.0,
            electricityExportKw: 6.0,
            phaseVoltageV: voltage,
            phaseCurrentA: [null, null, null],
            phaseImportKw: [null, null, null],
            phaseExportKw: [null, null, null],
            gas: null,
          );
      final base = build([null, null, null]);
      // Length mismatch short-circuits unequal.
      expect(base == build([1.0])).toBeFalsy();
      // Same length, one element differs.
      expect(base == build([1.0, null, null])).toBeFalsy();
      expect(base == build([null, null, null])).toBeTruthy();
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
