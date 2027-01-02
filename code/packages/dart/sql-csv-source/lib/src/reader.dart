abstract interface class CsvTableReader {
  String? readTable(String tableName);
}

final class MapCsvTableReader implements CsvTableReader {
  MapCsvTableReader(Map<String, String> tables)
      : _tables = Map<String, String>.unmodifiable(tables);

  final Map<String, String> _tables;

  @override
  String? readTable(String tableName) => _tables[tableName];
}

final class CallbackCsvTableReader implements CsvTableReader {
  const CallbackCsvTableReader(this._read);

  final String? Function(String tableName) _read;

  @override
  String? readTable(String tableName) => _read(tableName);
}
