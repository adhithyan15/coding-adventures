/// Constants, limits, and encoding bounds for the JavaScript lexer.
///
/// Standing Rule #20: All magic numbers, limits, and configuration values are
/// isolated in this module.
library;

/// Semantic version of the JavaScript lexer package.
const String javascriptLexerPackageVersion = '0.1.0';

/// Canonical default JavaScript edition version string.
const String defaultJavascriptVersion = 'javascript';

/// Supported JavaScript and ECMAScript edition version strings.
const List<String> supportedJavascriptVersions = <String>[
  'javascript',
  'es1',
  'es3',
  'es5',
  'es2015',
  'es2016',
  'es2017',
  'es2018',
  'es2019',
  'es2020',
  'es2021',
  'es2022',
  'es2023',
  'es2024',
  'es2025',
];

/// Closed mapping from user-supplied edition strings to canonical version strings.
const Map<String, String> javascriptVersionAliases = <String, String>{
  'javascript': 'javascript',
  '': 'javascript',
  'es1': 'es1',
  'es3': 'es3',
  'es5': 'es5',
  'es6': 'es2015',
  'es2015': 'es2015',
  'es2016': 'es2016',
  'es2017': 'es2017',
  'es2018': 'es2018',
  'es2019': 'es2019',
  'es2020': 'es2020',
  'es2021': 'es2021',
  'es2022': 'es2022',
  'es2023': 'es2023',
  'es2024': 'es2024',
  'es2025': 'es2025',
};

/// Maximum allowed source text length in UTF-16 code units (1 MB).
///
/// Prevents CWE-400 memory exhaustion attacks.
const int maxSourceLength = 1048576;

/// Minimum valid Unicode scalar value.
const int minUnicodeScalar = 0x0000;

/// Maximum valid Unicode scalar value.
const int maxUnicodeScalar = 0x10ffff;

/// High surrogate range lower bound.
const int highSurrogateMin = 0xd800;

/// Low surrogate range upper bound.
const int lowSurrogateMax = 0xdfff;
