const int maxTableNameLength = 256;
const int maxCsvBytes = 4194304;
const int maxColumns = 1024;
const int maxRows = 100000;
const int maxCellLength = 262144;

const int charNul = 0x00;
const int charLf = 0x0A;
const int charCr = 0x0D;
const int charDoubleQuote = 0x22;
const int charComma = 0x2C;

const int highSurrogateStart = 0xD800;
const int highSurrogateEnd = 0xDBFF;
const int lowSurrogateStart = 0xDC00;
const int lowSurrogateEnd = 0xDFFF;

const int asciiMaxCodePoint = 0x7F;
const int twoByteMaxCodePoint = 0x7FF;
const int utf8OneByte = 1;
const int utf8TwoBytes = 2;
const int utf8ThreeBytes = 3;
const int utf8FourBytes = 4;

const String emptyString = '';
const String boolTrueLiteral = 'true';
const String boolFalseLiteral = 'false';

const String canonicalIntPattern = r'^-?(?:0|[1-9][0-9]*)$';
const String canonicalFloatPattern =
    r'^-?(?:0|[1-9][0-9]*)(?:\.[0-9]+(?:[eE][+-]?[0-9]+)?|[eE][+-]?[0-9]+)$';

final RegExp canonicalIntRegex = RegExp(canonicalIntPattern);
final RegExp canonicalFloatRegex = RegExp(canonicalFloatPattern);
