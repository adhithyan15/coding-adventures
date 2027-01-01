import 'constants.dart';

Object? coerceCsvValue(String value) {
  if (value == emptyString) return null;
  if (value == boolTrueLiteral) return true;
  if (value == boolFalseLiteral) return false;

  if (canonicalIntRegex.hasMatch(value)) {
    final parsedInt = int.tryParse(value);
    if (parsedInt != null) return parsedInt;
    return value;
  }

  if (canonicalFloatRegex.hasMatch(value)) {
    final parsedDouble = double.tryParse(value);
    if (parsedDouble != null && parsedDouble.isFinite) return parsedDouble;
    return value;
  }

  return value;
}
