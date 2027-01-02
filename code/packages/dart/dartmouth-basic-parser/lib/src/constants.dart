const int maxSourceLength = 1048576;
const int maxTokenCount = 65536;
const int maxNestingDepth = 128;

const int highSurrogateStart = 0xD800;
const int highSurrogateEnd = 0xDBFF;
const int lowSurrogateStart = 0xDC00;
const int lowSurrogateEnd = 0xDFFF;

const String tokenTypeLParen = 'LPAREN';
const String tokenTypeRParen = 'RPAREN';
const String tokenTypeCaret = 'CARET';
const String tokenTypeMinus = 'MINUS';
const String tokenTypeNumber = 'NUMBER';
const String tokenTypeString = 'STRING';
const String tokenTypeName = 'NAME';
const String tokenTypeBuiltinFn = 'BUILTIN_FN';
const String tokenTypeUserFn = 'USER_FN';
const String tokenTypeNewline = 'NEWLINE';
const String tokenTypeEof = 'EOF';

const Set<String> exprAtomTokenTypes = <String>{
  tokenTypeNumber,
  tokenTypeString,
  tokenTypeName,
  tokenTypeBuiltinFn,
  tokenTypeUserFn,
};

const String dartmouthBasicTokensSha256 =
    'a6a22f56ab55330cb39febf2559142a40e4e3bb0d697c67a2ab419c5bf633779';
const String dartmouthBasicGrammarSha256 =
    '3aad87ff0db83b348f0d5f85176ea2478aef06e81327d72d66ce44fc4303f1b4';
