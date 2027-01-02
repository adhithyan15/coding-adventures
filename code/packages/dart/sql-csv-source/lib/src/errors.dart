import 'package:coding_adventures_sql_execution_engine/sql_execution_engine.dart'
    show SqlExecutionException;

import 'messages.dart';

enum SqlCsvSourceErrorKind {
  tableNotFound,
  invalidTableName,
  malformedCsv,
  invalidHeader,
  budgetExceeded,
}

sealed class SqlCsvSourceException implements SqlExecutionException, Exception {
  const SqlCsvSourceException._(this.kind, this.code, this.message);

  const factory SqlCsvSourceException.tableNotFound() =
      TableNotFoundCsvException;

  const factory SqlCsvSourceException.invalidTableName() =
      InvalidTableNameCsvException;

  const factory SqlCsvSourceException.malformedCsv() = MalformedCsvException;

  const factory SqlCsvSourceException.invalidHeader() =
      InvalidHeaderCsvException;

  const factory SqlCsvSourceException.budgetExceeded() =
      BudgetExceededCsvException;

  final SqlCsvSourceErrorKind kind;
  final String code;

  @override
  final String message;

  @override
  Object? get cause => null;

  @override
  String toString() => '$exceptionPrefix[$code]: $message';
}

final class TableNotFoundCsvException extends SqlCsvSourceException {
  const TableNotFoundCsvException()
      : super._(
          SqlCsvSourceErrorKind.tableNotFound,
          errorIdTableNotFound,
          msgTableNotFound,
        );
}

final class InvalidTableNameCsvException extends SqlCsvSourceException {
  const InvalidTableNameCsvException()
      : super._(
          SqlCsvSourceErrorKind.invalidTableName,
          errorIdInvalidTableName,
          msgInvalidTableName,
        );
}

final class MalformedCsvException extends SqlCsvSourceException {
  const MalformedCsvException()
      : super._(
          SqlCsvSourceErrorKind.malformedCsv,
          errorIdMalformedCsv,
          msgMalformedCsv,
        );
}

final class InvalidHeaderCsvException extends SqlCsvSourceException {
  const InvalidHeaderCsvException()
      : super._(
          SqlCsvSourceErrorKind.invalidHeader,
          errorIdInvalidHeader,
          msgInvalidHeader,
        );
}

final class BudgetExceededCsvException extends SqlCsvSourceException {
  const BudgetExceededCsvException()
      : super._(
          SqlCsvSourceErrorKind.budgetExceeded,
          errorIdBudgetExceeded,
          msgBudgetExceeded,
        );
}
