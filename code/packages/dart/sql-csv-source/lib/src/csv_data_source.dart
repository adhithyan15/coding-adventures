import 'package:coding_adventures_csv_parser/csv_parser.dart'
    show UnclosedQuoteException, parseCsv;
import 'package:coding_adventures_sql_execution_engine/sql_execution_engine.dart'
    show DataSource, Row;

import 'coerce.dart';
import 'constants.dart' as limits;
import 'errors.dart';
import 'reader.dart';

enum _HeaderScanState {
  fieldStart,
  inUnquotedField,
  inQuotedField,
  inQuotedMaybeEnd,
}

final class CsvDataSource implements DataSource {
  const CsvDataSource(
    this._reader, {
    this.maxTableNameLength = limits.maxTableNameLength,
    this.maxCsvBytes = limits.maxCsvBytes,
    this.maxColumns = limits.maxColumns,
    this.maxRows = limits.maxRows,
    this.maxCellLength = limits.maxCellLength,
  });

  final CsvTableReader _reader;
  final int maxTableNameLength;
  final int maxCsvBytes;
  final int maxColumns;
  final int maxRows;
  final int maxCellLength;

  @override
  List<String> schema(String tableName) {
    final content = _readValidatedContent(tableName);
    return _extractAndValidateHeader(content);
  }

  @override
  List<Row> scan(String tableName) {
    final content = _readValidatedContent(tableName);
    final header = _extractAndValidateHeader(content);
    if (header.isEmpty) return <Row>[];

    final List<Map<String, String>> rawRows;
    try {
      rawRows = parseCsv(content);
    } on UnclosedQuoteException {
      throw const SqlCsvSourceException.malformedCsv();
    }

    if (rawRows.length > maxRows) {
      throw const SqlCsvSourceException.budgetExceeded();
    }

    final result = <Row>[];
    for (final rawRow in rawRows) {
      final coerced = <String, Object?>{};
      for (final column in header) {
        final rawValue = rawRow[column] ?? limits.emptyString;
        if (rawValue.length > maxCellLength) {
          throw const SqlCsvSourceException.budgetExceeded();
        }
        coerced[column] = coerceCsvValue(rawValue);
      }
      result.add(coerced);
    }
    return result;
  }

  String _readValidatedContent(String tableName) {
    _validateTableName(tableName);
    final content = _reader.readTable(tableName);
    if (content == null) {
      throw const SqlCsvSourceException.tableNotFound();
    }
    _validateUtf16AndByteBudget(content);
    return content;
  }

  void _validateTableName(String tableName) {
    if (tableName.isEmpty || tableName.length > maxTableNameLength) {
      throw const SqlCsvSourceException.invalidTableName();
    }
    var index = 0;
    while (index < tableName.length) {
      final unit = tableName.codeUnitAt(index);
      if (unit == limits.charNul) {
        throw const SqlCsvSourceException.invalidTableName();
      }
      if (_isHighSurrogate(unit)) {
        if (index + 1 >= tableName.length ||
            !_isLowSurrogate(tableName.codeUnitAt(index + 1))) {
          throw const SqlCsvSourceException.invalidTableName();
        }
        index += 2;
        continue;
      }
      if (_isLowSurrogate(unit)) {
        throw const SqlCsvSourceException.invalidTableName();
      }
      index += 1;
    }
  }

  void _validateUtf16AndByteBudget(String content) {
    var totalBytes = 0;
    var index = 0;
    while (index < content.length) {
      final unit = content.codeUnitAt(index);
      if (_isHighSurrogate(unit)) {
        if (index + 1 >= content.length ||
            !_isLowSurrogate(content.codeUnitAt(index + 1))) {
          throw const SqlCsvSourceException.malformedCsv();
        }
        totalBytes += limits.utf8FourBytes;
        index += 2;
      } else if (_isLowSurrogate(unit)) {
        throw const SqlCsvSourceException.malformedCsv();
      } else if (unit <= limits.asciiMaxCodePoint) {
        totalBytes += limits.utf8OneByte;
        index += 1;
      } else if (unit <= limits.twoByteMaxCodePoint) {
        totalBytes += limits.utf8TwoBytes;
        index += 1;
      } else {
        totalBytes += limits.utf8ThreeBytes;
        index += 1;
      }

      if (totalBytes > maxCsvBytes) {
        throw const SqlCsvSourceException.budgetExceeded();
      }
    }
  }

  List<String> _extractAndValidateHeader(String content) {
    final columns = <String>[];
    final field = StringBuffer();
    var state = _HeaderScanState.fieldStart;
    var index = 0;
    var recordComplete = false;

    void emitColumn(String name) {
      if (columns.length >= maxColumns) {
        throw const SqlCsvSourceException.budgetExceeded();
      }
      columns.add(name);
    }

    void writeCodeUnit(int unit) {
      if (field.length >= maxCellLength) {
        throw const SqlCsvSourceException.budgetExceeded();
      }
      field.writeCharCode(unit);
    }

    while (index < content.length && !recordComplete) {
      final unit = content.codeUnitAt(index);
      switch (state) {
        case _HeaderScanState.fieldStart:
          if (unit == limits.charDoubleQuote) {
            state = _HeaderScanState.inQuotedField;
          } else if (unit == limits.charComma) {
            emitColumn(limits.emptyString);
          } else if (unit == limits.charLf || unit == limits.charCr) {
            if (columns.isNotEmpty) {
              emitColumn(limits.emptyString);
            }
            recordComplete = true;
          } else {
            writeCodeUnit(unit);
            state = _HeaderScanState.inUnquotedField;
          }
          break;
        case _HeaderScanState.inUnquotedField:
          if (unit == limits.charComma) {
            emitColumn(field.toString());
            field.clear();
            state = _HeaderScanState.fieldStart;
          } else if (unit == limits.charLf || unit == limits.charCr) {
            emitColumn(field.toString());
            field.clear();
            recordComplete = true;
          } else {
            writeCodeUnit(unit);
          }
          break;
        case _HeaderScanState.inQuotedField:
          if (unit == limits.charDoubleQuote) {
            state = _HeaderScanState.inQuotedMaybeEnd;
          } else {
            writeCodeUnit(unit);
          }
          break;
        case _HeaderScanState.inQuotedMaybeEnd:
          if (unit == limits.charDoubleQuote) {
            writeCodeUnit(limits.charDoubleQuote);
            state = _HeaderScanState.inQuotedField;
          } else if (unit == limits.charComma) {
            emitColumn(field.toString());
            field.clear();
            state = _HeaderScanState.fieldStart;
          } else if (unit == limits.charLf || unit == limits.charCr) {
            emitColumn(field.toString());
            field.clear();
            recordComplete = true;
          } else {
            writeCodeUnit(unit);
            state = _HeaderScanState.inUnquotedField;
          }
          break;
      }
      index += 1;
    }

    if (state == _HeaderScanState.inQuotedField) {
      throw const SqlCsvSourceException.malformedCsv();
    }

    if (!recordComplete) {
      if (state == _HeaderScanState.inUnquotedField ||
          state == _HeaderScanState.inQuotedMaybeEnd) {
        emitColumn(field.toString());
      } else if (columns.isNotEmpty) {
        emitColumn(limits.emptyString);
      }
    }

    if (columns.isEmpty) return <String>[];

    final seen = <String>{};
    for (final column in columns) {
      if (column.trim().isEmpty || !seen.add(column)) {
        throw const SqlCsvSourceException.invalidHeader();
      }
    }
    return columns;
  }

  static bool _isHighSurrogate(int unit) =>
      unit >= limits.highSurrogateStart && unit <= limits.highSurrogateEnd;

  static bool _isLowSurrogate(int unit) =>
      unit >= limits.lowSurrogateStart && unit <= limits.lowSurrogateEnd;
}
