/// Strict bounded DSMR 5.0.2 P1 telegram framing and telemetry decoding.
///
/// Transcribed from the Rust `dsmr-p1-protocol` crate: the same gates in
/// the same order (empty, size, ASCII, CRLF, terminator, checksum text,
/// checksum value, header, per-line OBIS shape), the same 24 allowlisted
/// OBIS references plus single-channel `0-<n>:24.2.1` gas readings, and
/// the same 13-variant error vocabulary with byte-exact messages.
library;

/// Crate version this lane mirrors.
const String version = '0.1.0';

/// The only accepted `1-3:0.2.8` output version.
const String dsmrOutputVersion = '50';

/// Default ceiling for [`parseTelegram`].
const int defaultMaxTelegramBytes = 8 * 1024;

/// One decoded DSMR P1 telegram: identification strings, electricity
/// tallies, tariff state, per-phase readings, and the gas reading.
final class DsmrP1Telegram {
  const DsmrP1Telegram({
    required this.header,
    required this.version,
    required this.timestamp,
    required this.equipmentId,
    required this.electricityImportTariff1Kwh,
    required this.electricityImportTariff2Kwh,
    required this.electricityExportTariff1Kwh,
    required this.electricityExportTariff2Kwh,
    required this.activeTariff,
    required this.electricityImportKw,
    required this.electricityExportKw,
    required this.phaseVoltageV,
    required this.phaseCurrentA,
    required this.phaseImportKw,
    required this.phaseExportKw,
    required this.gas,
  });

  /// Header line without the leading `/`.
  final String header;

  /// `1-3:0.2.8` output version (always `"50"`).
  final String version;

  /// `0-0:1.0.0` timestamp (`YYMMDDhhmmss` + `S`/`W`).
  final String timestamp;

  /// `0-0:96.1.1` equipment identifier (even-length hex).
  final String equipmentId;

  /// Import tallies in kWh (tariffs 1 and 2).
  final double electricityImportTariff1Kwh;
  final double electricityImportTariff2Kwh;

  /// Export tallies in kWh (tariffs 1 and 2).
  final double electricityExportTariff1Kwh;
  final double electricityExportTariff2Kwh;

  /// `0-0:96.14.0` active tariff indicator (4 digits).
  final String activeTariff;

  /// Instantaneous import/export power in kW.
  final double electricityImportKw;
  final double electricityExportKw;

  /// Per-phase voltage (V), current (A), and import/export power (kW).
  /// Entries stay `null` when the telegram omits that phase.
  final List<double?> phaseVoltageV;
  final List<double?> phaseCurrentA;
  final List<double?> phaseImportKw;
  final List<double?> phaseExportKw;

  /// Gas reading, when the telegram carries a `0-<n>:24.2.1` line.
  final DsmrGasReading? gas;

  @override
  bool operator ==(Object other) =>
      other is DsmrP1Telegram &&
      other.header == header &&
      other.version == version &&
      other.timestamp == timestamp &&
      other.equipmentId == equipmentId &&
      other.electricityImportTariff1Kwh == electricityImportTariff1Kwh &&
      other.electricityImportTariff2Kwh == electricityImportTariff2Kwh &&
      other.electricityExportTariff1Kwh == electricityExportTariff1Kwh &&
      other.electricityExportTariff2Kwh == electricityExportTariff2Kwh &&
      other.activeTariff == activeTariff &&
      other.electricityImportKw == electricityImportKw &&
      other.electricityExportKw == electricityExportKw &&
      _listEquals(other.phaseVoltageV, phaseVoltageV) &&
      _listEquals(other.phaseCurrentA, phaseCurrentA) &&
      _listEquals(other.phaseImportKw, phaseImportKw) &&
      _listEquals(other.phaseExportKw, phaseExportKw) &&
      other.gas == gas;

  @override
  int get hashCode => Object.hash(
        header,
        version,
        timestamp,
        equipmentId,
        electricityImportTariff1Kwh,
        electricityImportTariff2Kwh,
        electricityExportTariff1Kwh,
        electricityExportTariff2Kwh,
        activeTariff,
        electricityImportKw,
        electricityExportKw,
        Object.hashAll(phaseVoltageV),
        Object.hashAll(phaseCurrentA),
        Object.hashAll(phaseImportKw),
        Object.hashAll(phaseExportKw),
        gas,
      );

  @override
  String toString() => 'DsmrP1Telegram($header @ $timestamp)';
}

bool _listEquals(List<double?> a, List<double?> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// One `0-<n>:24.2.1` gas reading: timestamp plus cubic metres.
final class DsmrGasReading {
  const DsmrGasReading({required this.timestamp, required this.cubicMetres});

  final String timestamp;
  final double cubicMetres;

  @override
  bool operator ==(Object other) =>
      other is DsmrGasReading &&
      other.timestamp == timestamp &&
      other.cubicMetres == cubicMetres;

  @override
  int get hashCode => Object.hash(timestamp, cubicMetres);

  @override
  String toString() => 'DsmrGasReading($timestamp $cubicMetres m3)';
}

/// Base of the 13-variant parse-failure vocabulary. [toString] mirrors
/// the Rust `Display` text byte-for-byte; [debugName] is the class name.
sealed class DsmrP1Error implements Exception {
  const DsmrP1Error();

  String get debugName;
}

/// Input was empty.
final class Empty extends DsmrP1Error {
  const Empty();

  @override
  String get debugName => 'Empty';

  @override
  bool operator ==(Object other) => other is Empty;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'DSMR P1 telegram is empty';
}

/// Input exceeded the byte limit.
final class TooLarge extends DsmrP1Error {
  const TooLarge(this.limit);

  final int limit;

  @override
  String get debugName => 'TooLarge';

  @override
  bool operator ==(Object other) => other is TooLarge && other.limit == limit;

  @override
  int get hashCode => limit.hashCode;

  @override
  String toString() => 'DSMR P1 telegram exceeds $limit bytes';
}

/// Input held bytes outside printable ASCII plus CR/LF.
final class NonAscii extends DsmrP1Error {
  const NonAscii();

  @override
  String get debugName => 'NonAscii';

  @override
  bool operator ==(Object other) => other is NonAscii;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'DSMR P1 telegram must contain ASCII bytes only';
}

/// A bare CR or LF broke the CRLF rule.
final class InvalidLineEnding extends DsmrP1Error {
  const InvalidLineEnding();

  @override
  String get debugName => 'InvalidLineEnding';

  @override
  bool operator ==(Object other) => other is InvalidLineEnding;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'DSMR P1 telegram must use CRLF line endings';
}

/// Header line shape or the blank line after it was wrong.
final class InvalidHeader extends DsmrP1Error {
  const InvalidHeader();

  @override
  String get debugName => 'InvalidHeader';

  @override
  bool operator ==(Object other) => other is InvalidHeader;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'DSMR P1 telegram has an invalid header';
}

/// The `!` terminator or the trailing `HHHH\r\n` span was malformed.
final class InvalidTerminator extends DsmrP1Error {
  const InvalidTerminator();

  @override
  String get debugName => 'InvalidTerminator';

  @override
  bool operator ==(Object other) => other is InvalidTerminator;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'DSMR P1 telegram has an invalid terminator';
}

/// Checksum text was not four hex characters.
final class InvalidChecksumText extends DsmrP1Error {
  const InvalidChecksumText();

  @override
  String get debugName => 'InvalidChecksumText';

  @override
  bool operator ==(Object other) => other is InvalidChecksumText;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'DSMR P1 checksum must be four hexadecimal characters';
}

/// CRC-16 over header-through-`!` disagreed with the transmitted value.
final class ChecksumMismatch extends DsmrP1Error {
  const ChecksumMismatch({required this.expected, required this.actual});

  final int expected;
  final int actual;

  @override
  String get debugName => 'ChecksumMismatch';

  @override
  bool operator ==(Object other) =>
      other is ChecksumMismatch &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() =>
      'DSMR P1 checksum mismatch: expected ${_hex4(expected)}, got ${_hex4(actual)}';
}

String _hex4(int value) =>
    value.toRadixString(16).toUpperCase().padLeft(4, '0');

/// A data line failed the `OBIS(...)...` shape or group grammar.
final class InvalidLine extends DsmrP1Error {
  const InvalidLine(this.line);

  final String line;

  @override
  String get debugName => 'InvalidLine';

  @override
  bool operator ==(Object other) => other is InvalidLine && other.line == line;

  @override
  int get hashCode => line.hashCode;

  @override
  String toString() => 'invalid DSMR P1 data line `$line`';
}

/// An allowlisted field repeated.
final class DuplicateField extends DsmrP1Error {
  const DuplicateField(this.field);

  final String field;

  @override
  String get debugName => 'DuplicateField';

  @override
  bool operator ==(Object other) =>
      other is DuplicateField && other.field == field;

  @override
  int get hashCode => field.hashCode;

  @override
  String toString() => 'duplicate DSMR P1 field `$field`';
}

/// A required field never appeared.
final class MissingField extends DsmrP1Error {
  const MissingField(this.field);

  final String field;

  @override
  String get debugName => 'MissingField';

  @override
  bool operator ==(Object other) =>
      other is MissingField && other.field == field;

  @override
  int get hashCode => field.hashCode;

  @override
  String toString() => 'DSMR P1 telegram is missing `$field`';
}

/// A field value failed its validator.
final class InvalidField extends DsmrP1Error {
  const InvalidField({required this.field, required this.value});

  final String field;
  final String value;

  @override
  String get debugName => 'InvalidField';

  @override
  bool operator ==(Object other) =>
      other is InvalidField && other.field == field && other.value == value;

  @override
  int get hashCode => Object.hash(field, value);

  @override
  String toString() => 'invalid DSMR P1 $field value `$value`';
}

/// A numeric field carried the wrong unit.
final class WrongUnit extends DsmrP1Error {
  const WrongUnit({required this.field, required this.unit});

  final String field;
  final String unit;

  @override
  String get debugName => 'WrongUnit';

  @override
  bool operator ==(Object other) =>
      other is WrongUnit && other.field == field && other.unit == unit;

  @override
  int get hashCode => Object.hash(field, unit);

  @override
  String toString() => 'DSMR P1 $field has unexpected unit `$unit`';
}

/// Parses one telegram with the default 8 KiB ceiling.
DsmrP1Telegram parseTelegram(List<int> bytes) =>
    parseTelegramWithLimit(bytes, defaultMaxTelegramBytes);

/// Parses one telegram, rejecting inputs over [maxBytes] bytes.
DsmrP1Telegram parseTelegramWithLimit(List<int> bytes, int maxBytes) {
  if (bytes.isEmpty) throw const Empty();
  if (bytes.length > maxBytes) throw TooLarge(maxBytes);
  if (!bytes.every((byte) =>
      byte == 0x0d || byte == 0x0a || (byte >= 0x20 && byte <= 0x7e))) {
    throw const NonAscii();
  }
  _validateCrlf(bytes);

  final bang = bytes.lastIndexOf(0x21);
  if (bang < 0) throw const InvalidTerminator();
  if (bang + 7 != bytes.length ||
      bytes[bang + 5] != 0x0d ||
      bytes[bang + 6] != 0x0a) {
    throw const InvalidTerminator();
  }
  final checksumText = String.fromCharCodes(bytes, bang + 1, bang + 5);
  if (checksumText.length != 4 || !_isHex(checksumText)) {
    throw const InvalidChecksumText();
  }
  // Validated above: exactly four hex digits, so this cannot fail.
  final actual = int.parse(checksumText, radix: 16);
  final expected = crc16(bytes.sublist(0, bang + 1));
  if (expected != actual) {
    throw ChecksumMismatch(expected: expected, actual: actual);
  }

  final content = String.fromCharCodes(bytes, 0, bang);
  final lines = content.split('\r\n');
  if (lines.isEmpty) throw const InvalidHeader();
  final header = lines[0];
  if (!header.startsWith('/') ||
      header.length < 5 ||
      header.length > 96 ||
      !_isPrintable(header)) {
    throw const InvalidHeader();
  }
  if (lines.length < 2 || lines[1] != '') throw const InvalidHeader();

  final builder = _TelegramBuilder(header.substring(1));
  final dataLines = lines.sublist(2);
  if (dataLines.isNotEmpty && dataLines.last == '') {
    dataLines.removeLast();
  }
  for (final line in dataLines) {
    if (line.isEmpty) throw InvalidLine(line);
    final open = line.indexOf('(');
    if (open < 0) throw InvalidLine(line);
    if (!line.endsWith(')') ||
        open == 0 ||
        !_isObisPrefix(line.substring(0, open))) {
      throw InvalidLine(line);
    }
    builder.parseLine(line.substring(0, open), line.substring(open));
  }
  return builder.finish();
}

bool _isHex(String text) {
  for (var i = 0; i < text.length; i++) {
    final unit = text.codeUnitAt(i);
    final digit = unit >= 0x30 && unit <= 0x39;
    final upper = unit >= 0x41 && unit <= 0x46;
    final lower = unit >= 0x61 && unit <= 0x66;
    if (!digit && !upper && !lower) return false;
  }
  return true;
}

bool _isPrintable(String text) {
  for (var i = 0; i < text.length; i++) {
    final unit = text.codeUnitAt(i);
    if (unit < 0x20 || unit > 0x7e) return false;
  }
  return true;
}

bool _isObisPrefix(String text) {
  for (var i = 0; i < text.length; i++) {
    final unit = text.codeUnitAt(i);
    final digit = unit >= 0x30 && unit <= 0x39;
    if (!digit && unit != 0x2d && unit != 0x3a && unit != 0x2e) return false;
  }
  return true;
}

/// CRC-16/ARC over [bytes]: reflected, poly `0xA001`, init zero.
/// `crc16("123456789") == 0xbb3d`.
int crc16(List<int> bytes) {
  var crc = 0;
  for (final byte in bytes) {
    crc ^= byte;
    for (var i = 0; i < 8; i++) {
      crc = (crc & 1 == 1) ? ((crc >> 1) ^ 0xa001) : (crc >> 1);
    }
  }
  // All intermediates stay under 2^16: `^ byte` keeps 16 bits, and
  // `(crc >> 1) ^ 0xa001` xors a 15-bit value with a 16-bit constant.
  return crc & 0xffff;
}

void _validateCrlf(List<int> bytes) {
  for (var index = 0; index < bytes.length; index++) {
    final byte = bytes[index];
    if (byte == 0x0a && (index == 0 || bytes[index - 1] != 0x0d)) {
      throw const InvalidLineEnding();
    }
    if (byte == 0x0d &&
        (index + 1 >= bytes.length || bytes[index + 1] != 0x0a)) {
      throw const InvalidLineEnding();
    }
  }
}

final class _TelegramBuilder {
  _TelegramBuilder(this.header);

  final String header;
  final Set<String> seen = <String>{};
  String? version;
  String? timestamp;
  String? equipmentId;
  double? import1;
  double? import2;
  double? export1;
  double? export2;
  String? activeTariff;
  double? importKw;
  double? exportKw;
  final List<double?> voltage = List<double?>.filled(3, null);
  final List<double?> current = List<double?>.filled(3, null);
  final List<double?> phaseImport = List<double?>.filled(3, null);
  final List<double?> phaseExport = List<double?>.filled(3, null);
  DsmrGasReading? gas;

  void parseLine(String obis, String groups) {
    _parseGroups(groups);
    switch (obis) {
      case '1-3:0.2.8':
        version = _uniqueText('version', groups, _validateVersion);
      case '0-0:1.0.0':
        timestamp = _uniqueText('timestamp', groups, _validateTimestamp);
      case '0-0:96.1.1':
        equipmentId = _uniqueText('equipment_id', groups, _validateEquipmentId);
      case '1-0:1.8.1':
        import1 = _uniqueNumber('import_tariff_1', groups, 'kWh');
      case '1-0:1.8.2':
        import2 = _uniqueNumber('import_tariff_2', groups, 'kWh');
      case '1-0:2.8.1':
        export1 = _uniqueNumber('export_tariff_1', groups, 'kWh');
      case '1-0:2.8.2':
        export2 = _uniqueNumber('export_tariff_2', groups, 'kWh');
      case '0-0:96.14.0':
        activeTariff = _uniqueText('active_tariff', groups, _validateTariff);
      case '1-0:1.7.0':
        importKw = _uniqueNumber('import_power', groups, 'kW');
      case '1-0:2.7.0':
        exportKw = _uniqueNumber('export_power', groups, 'kW');
      case '1-0:32.7.0':
        voltage[0] = _uniqueNumber('voltage_l1', groups, 'V');
      case '1-0:52.7.0':
        voltage[1] = _uniqueNumber('voltage_l2', groups, 'V');
      case '1-0:72.7.0':
        voltage[2] = _uniqueNumber('voltage_l3', groups, 'V');
      case '1-0:31.7.0':
        current[0] = _uniqueNumber('current_l1', groups, 'A');
      case '1-0:51.7.0':
        current[1] = _uniqueNumber('current_l2', groups, 'A');
      case '1-0:71.7.0':
        current[2] = _uniqueNumber('current_l3', groups, 'A');
      case '1-0:21.7.0':
        phaseImport[0] = _uniqueNumber('import_power_l1', groups, 'kW');
      case '1-0:41.7.0':
        phaseImport[1] = _uniqueNumber('import_power_l2', groups, 'kW');
      case '1-0:61.7.0':
        phaseImport[2] = _uniqueNumber('import_power_l3', groups, 'kW');
      case '1-0:22.7.0':
        phaseExport[0] = _uniqueNumber('export_power_l1', groups, 'kW');
      case '1-0:42.7.0':
        phaseExport[1] = _uniqueNumber('export_power_l2', groups, 'kW');
      case '1-0:62.7.0':
        phaseExport[2] = _uniqueNumber('export_power_l3', groups, 'kW');
      default:
        if (_isGasReading(obis)) {
          gas = _uniqueGas(groups);
        }
      // Unknown OBIS references are ignored, like the Rust `_ => {}`.
    }
  }

  String _uniqueText(
      String field, String groups, bool Function(String) validate) {
    _mark(field);
    final value = _singleGroup(groups);
    if (!validate(value)) throw InvalidField(field: field, value: value);
    return value;
  }

  double _uniqueNumber(String field, String groups, String expectedUnit) {
    _mark(field);
    final value = _singleGroup(groups);
    final star = value.indexOf('*');
    if (star < 0) throw InvalidField(field: field, value: value);
    final number = value.substring(0, star);
    final unit = value.substring(star + 1);
    if (unit != expectedUnit) throw WrongUnit(field: field, unit: unit);
    return _parseNonNegative(field, number);
  }

  DsmrGasReading _uniqueGas(String groups) {
    _mark('gas');
    final values = _parseGroups(groups);
    if (values.length != 2 || !_validateTimestamp(values[0])) {
      throw InvalidField(field: 'gas', value: groups);
    }
    final star = values[1].indexOf('*');
    if (star < 0) throw InvalidField(field: 'gas', value: groups);
    final unit = values[1].substring(star + 1);
    if (unit != 'm3') throw WrongUnit(field: 'gas', unit: unit);
    return DsmrGasReading(
      timestamp: values[0],
      cubicMetres: _parseNonNegative('gas', values[1].substring(0, star)),
    );
  }

  void _mark(String field) {
    if (!seen.add(field)) throw DuplicateField(field);
  }

  DsmrP1Telegram finish() => DsmrP1Telegram(
        header: header,
        version: _required(version, 'version'),
        timestamp: _required(timestamp, 'timestamp'),
        equipmentId: _required(equipmentId, 'equipment_id'),
        electricityImportTariff1Kwh: _required(import1, 'import_tariff_1'),
        electricityImportTariff2Kwh: _required(import2, 'import_tariff_2'),
        electricityExportTariff1Kwh: _required(export1, 'export_tariff_1'),
        electricityExportTariff2Kwh: _required(export2, 'export_tariff_2'),
        activeTariff: _required(activeTariff, 'active_tariff'),
        electricityImportKw: _required(importKw, 'import_power'),
        electricityExportKw: _required(exportKw, 'export_power'),
        phaseVoltageV: voltage,
        phaseCurrentA: current,
        phaseImportKw: phaseImport,
        phaseExportKw: phaseExport,
        gas: gas,
      );
}

T _required<T>(T? value, String field) {
  if (value == null) throw MissingField(field);
  return value;
}

String _singleGroup(String groups) {
  final values = _parseGroups(groups);
  if (values.length != 1) throw InvalidLine(groups);
  return values[0];
}

List<String> _parseGroups(String groups) {
  final values = <String>[];
  var remaining = groups;
  while (remaining.startsWith('(')) {
    final close = remaining.indexOf(')', 1);
    if (close < 0) throw InvalidLine(groups);
    final value = remaining.substring(1, close);
    if (value.isEmpty) throw InvalidLine(groups);
    values.add(value);
    remaining = remaining.substring(close + 1);
  }
  if (remaining.isNotEmpty || values.isEmpty) throw InvalidLine(groups);
  return values;
}

bool _validateVersion(String value) => value == dsmrOutputVersion;

bool _validateTimestamp(String value) {
  if (value.length != 13) return false;
  for (var i = 0; i < 12; i++) {
    final unit = value.codeUnitAt(i);
    if (unit < 0x30 || unit > 0x39) return false;
  }
  final last = value.codeUnitAt(12);
  return last == 0x53 || last == 0x57;
}

bool _validateEquipmentId(String value) {
  if (value.isEmpty || value.length > 96 || value.length.isOdd) return false;
  return _isHex(value);
}

bool _validateTariff(String value) {
  if (value.length != 4) return false;
  for (var i = 0; i < 4; i++) {
    final unit = value.codeUnitAt(i);
    if (unit < 0x30 || unit > 0x39) return false;
  }
  return true;
}

double _parseNonNegative(String field, String value) {
  // Rust `f64::from_str` rejects whitespace; `double.parse` trims ASCII
  // spaces. Only the space byte can reach here (the ASCII gate admits no
  // other whitespace inside a group), so rejecting it keeps both lanes
  // identical on every input.
  if (value.contains(' ')) throw InvalidField(field: field, value: value);
  double parsed;
  try {
    parsed = double.parse(value);
  } on FormatException {
    throw InvalidField(field: field, value: value);
  }
  if (!parsed.isFinite || parsed < 0.0) {
    throw InvalidField(field: field, value: value);
  }
  return parsed;
}

bool _isGasReading(String obis) {
  if (!obis.startsWith('0-') || !obis.endsWith(':24.2.1')) return false;
  final channel = obis.substring(2, obis.length - ':24.2.1'.length);
  return channel.length == 1 &&
      channel.codeUnitAt(0) >= 0x30 &&
      channel.codeUnitAt(0) <= 0x39;
}
