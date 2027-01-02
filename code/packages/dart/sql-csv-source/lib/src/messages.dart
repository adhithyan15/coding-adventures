const String exceptionPrefix = 'SqlCsvSourceException';
const String redactedValue = '<redacted>';
const String invalidValue = '<invalid>';

const String errorIdTableNotFound = 'SQL_CSV_TABLE_NOT_FOUND';
const String errorIdInvalidTableName = 'SQL_CSV_INVALID_TABLE_NAME';
const String errorIdMalformedCsv = 'SQL_CSV_MALFORMED_CSV';
const String errorIdInvalidHeader = 'SQL_CSV_INVALID_HEADER';
const String errorIdBudgetExceeded = 'SQL_CSV_BUDGET_EXCEEDED';

const String msgTableNotFound =
    'Requested CSV table $redactedValue was not found.';
const String msgInvalidTableName =
    'Table name $invalidValue violates validation constraints.';
const String msgMalformedCsv =
    'CSV payload could not be decoded according to RFC 4180 and UTF-8 rules.';
const String msgInvalidHeader =
    'CSV header row contains an empty or duplicate column name.';
const String msgBudgetExceeded =
    'CSV input exceeded configured safety budget limits.';
