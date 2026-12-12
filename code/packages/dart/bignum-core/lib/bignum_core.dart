/// Arbitrary-precision arithmetic from scratch. The Dart lane of
/// `bignum-core`: a sign-magnitude [`BigInteger`] core plus the exact
/// [`BigRational`] and [`BigDecimal`] rungs and the correctly-rounded
/// [`BigDouble`] float.
library;

export 'src/big_integer.dart';
export 'src/decimal.dart';
export 'src/float.dart';
export 'src/rational.dart';
