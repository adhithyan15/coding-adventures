/// Minimal JVM class-file parser and one-method class builder.
///
/// The Dart lane of the Rust `jvm-class-file` crate: parses a
/// deliberately small subset of the class-file format
/// ([parseClassFile]) and builds minimal one-method class files
/// for tests and bootstrap tooling ([buildMinimalClassFile]).
///
/// Error behaviour mirrors the source exactly: the single
/// [ClassFileFormatError] carries the source's message text
/// verbatim. Values the source types as `u16`/`i32` (versions,
/// flags, integer constants) are [int]s here; values outside the
/// source type's range throw [RangeError] before any domain check
/// runs (fail-loud representability policy).
import 'dart:convert' as convert;
import 'dart:typed_data';

// Constant-pool tags (private, mirroring the source).
const int _constantUtf8 = 1;
const int _constantInteger = 3;
const int _constantLong = 5;
const int _constantDouble = 6;
const int _constantClass = 7;
const int _constantString = 8;
const int _constantFieldref = 9;
const int _constantMethodref = 10;
const int _constantNameAndType = 12;

/// Class/method access flag `ACC_PUBLIC` (0x0001).
const int accPublic = 0x0001;

/// Method access flag `ACC_STATIC` (0x0008).
const int accStatic = 0x0008;

/// Class access flag `ACC_SUPER` (0x0020).
const int accSuper = 0x0020;

/// `aconst_null` (0x01) — push `null` onto the stack (Lispy `nil`).
const int aconstNull = 0x01;

/// `aload` (0x19) — load a reference local onto the stack.
const int aload = 0x19;

/// `astore` (0x3A) — store a reference into a local.
const int astore = 0x3A;

/// `dup` (0x59) — duplicate the top-of-stack value.
const int dup = 0x59;

/// `aaload` (0x32) — load a reference array element (`car`/`cdr`).
const int aaload = 0x32;

/// `aastore` (0x53) — store a reference into an array.
const int aastore = 0x53;

/// `anewarray` (0xBD) — allocate a reference array (cons cells).
const int anewarray = 0xBD;

/// `ifnull` (0xC6) — branch if the top of stack is `null`.
const int ifnull = 0xC6;

/// `ifnonnull` (0xC7) — branch if the top of stack is not `null`.
const int ifnonnull = 0xC7;

/// `goto` (0xA7) — unconditional branch.
const int gotoOpcode = 0xA7;

/// `swap` (0x5F) — swap the top two stack values.
const int swap = 0x5F;

/// A class-file format violation — the single error type.
///
/// [message] carries the source's text verbatim; `toString` is the
/// message, mirroring the source's `Display`. Equality compares
/// the message, mirroring the source's derived `PartialEq`.
final class ClassFileFormatError {
  const ClassFileFormatError(this.message);

  /// The source's error text, verbatim.
  final String message;

  @override
  bool operator ==(Object other) =>
      other is ClassFileFormatError && other.message == message;

  @override
  int get hashCode => message.hashCode;

  @override
  String toString() => message;
}

ClassFileFormatError _error(String message) => ClassFileFormatError(message);

bool _listsEqual<T>(List<T> a, List<T> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// A class-file version (major/minor are `u16`s).
final class JvmClassVersion {
  const JvmClassVersion({required this.major, required this.minor});

  final int major;
  final int minor;

  @override
  bool operator ==(Object other) =>
      other is JvmClassVersion && other.major == major && other.minor == minor;

  @override
  int get hashCode => Object.hash(major, minor);

  @override
  String toString() => 'JvmClassVersion($major.$minor)';
}

/// A constant-pool entry. Subclasses mirror the source's
/// `JvmConstantPoolEntry` variants (`Cp` prefix because `String`
/// and `Integer` would collide with `dart:core`).
sealed class JvmConstantPoolEntry {
  const JvmConstantPoolEntry();

  /// The source's derived-`Debug` rendering, used verbatim in the
  /// "not a loadable constant" message.
  String get _debug;
}

/// `Utf8` entry: a decoded (modified-UTF-8) string.
final class CpUtf8 extends JvmConstantPoolEntry {
  const CpUtf8(this.value);

  final String value;

  @override
  // Dead: `Utf8` is loadable, so `resolveConstant` matches it
  // before the `other` arm that renders `_debug` — kept because
  // the getter is one shared interface.
  String get _debug => 'Utf8(${_rustDebugStr(value)})';

  @override
  bool operator ==(Object other) => other is CpUtf8 && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'CpUtf8($value)';
}

/// `Integer` entry: a signed 32-bit constant.
final class CpInteger extends JvmConstantPoolEntry {
  const CpInteger(this.value);

  /// The `i32` value.
  final int value;

  @override
  // Dead: loadable (see [CpUtf8._debug]).
  String get _debug => 'Integer($value)';

  @override
  bool operator ==(Object other) => other is CpInteger && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'CpInteger($value)';
}

/// `Long` entry: a signed 64-bit constant (wide: occupies two slots).
final class CpLong extends JvmConstantPoolEntry {
  const CpLong(this.value);

  /// The `i64` value (exact in a 64-bit [int]).
  final int value;

  @override
  // Dead: loadable (see [CpUtf8._debug]).
  String get _debug => 'Long($value)';

  @override
  bool operator ==(Object other) => other is CpLong && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'CpLong($value)';
}

/// `Double` entry: a 64-bit float constant (wide: two slots).
final class CpDouble extends JvmConstantPoolEntry {
  const CpDouble(this.value);

  final double value;

  @override
  // Dead: loadable (see [CpUtf8._debug]).
  String get _debug => 'Double(${_rustDebugFloat(value)})';

  @override
  bool operator ==(Object other) => other is CpDouble && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'CpDouble($value)';
}

/// `Class` entry: names a class via a `Utf8` entry.
final class CpClass extends JvmConstantPoolEntry {
  const CpClass({required this.nameIndex});

  final int nameIndex;

  @override
  String get _debug => 'Class { name_index: $nameIndex }';

  @override
  bool operator ==(Object other) =>
      other is CpClass && other.nameIndex == nameIndex;

  @override
  int get hashCode => nameIndex.hashCode;

  @override
  String toString() => 'CpClass($nameIndex)';
}

/// `String` entry: a string constant via a `Utf8` entry.
final class CpString extends JvmConstantPoolEntry {
  const CpString({required this.stringIndex});

  final int stringIndex;

  @override
  // Dead: loadable (see [CpUtf8._debug]).
  String get _debug => 'String { string_index: $stringIndex }';

  @override
  bool operator ==(Object other) =>
      other is CpString && other.stringIndex == stringIndex;

  @override
  int get hashCode => stringIndex.hashCode;

  @override
  String toString() => 'CpString($stringIndex)';
}

/// `NameAndType` entry: a member name plus descriptor.
final class CpNameAndType extends JvmConstantPoolEntry {
  const CpNameAndType({required this.nameIndex, required this.descriptorIndex});

  final int nameIndex;
  final int descriptorIndex;

  @override
  String get _debug =>
      'NameAndType { name_index: $nameIndex, descriptor_index: $descriptorIndex }';

  @override
  bool operator ==(Object other) =>
      other is CpNameAndType &&
      other.nameIndex == nameIndex &&
      other.descriptorIndex == descriptorIndex;

  @override
  int get hashCode => Object.hash(nameIndex, descriptorIndex);

  @override
  String toString() => 'CpNameAndType($nameIndex, $descriptorIndex)';
}

/// `Fieldref` entry: a symbolic field reference.
final class CpFieldref extends JvmConstantPoolEntry {
  const CpFieldref({required this.classIndex, required this.nameAndTypeIndex});

  final int classIndex;
  final int nameAndTypeIndex;

  @override
  String get _debug =>
      'Fieldref { class_index: $classIndex, name_and_type_index: $nameAndTypeIndex }';

  @override
  bool operator ==(Object other) =>
      other is CpFieldref &&
      other.classIndex == classIndex &&
      other.nameAndTypeIndex == nameAndTypeIndex;

  @override
  int get hashCode => Object.hash(classIndex, nameAndTypeIndex);

  @override
  String toString() => 'CpFieldref($classIndex, $nameAndTypeIndex)';
}

/// `Methodref` entry: a symbolic method reference.
final class CpMethodref extends JvmConstantPoolEntry {
  const CpMethodref({required this.classIndex, required this.nameAndTypeIndex});

  final int classIndex;
  final int nameAndTypeIndex;

  @override
  String get _debug =>
      'Methodref { class_index: $classIndex, name_and_type_index: $nameAndTypeIndex }';

  @override
  bool operator ==(Object other) =>
      other is CpMethodref &&
      other.classIndex == classIndex &&
      other.nameAndTypeIndex == nameAndTypeIndex;

  @override
  int get hashCode => Object.hash(classIndex, nameAndTypeIndex);

  @override
  String toString() => 'CpMethodref($classIndex, $nameAndTypeIndex)';
}

/// A resolved field reference: owning class, name, descriptor.
final class JvmFieldReference {
  const JvmFieldReference(
      {required this.className, required this.name, required this.descriptor});

  final String className;
  final String name;
  final String descriptor;

  @override
  bool operator ==(Object other) =>
      other is JvmFieldReference &&
      other.className == className &&
      other.name == name &&
      other.descriptor == descriptor;

  @override
  int get hashCode => Object.hash(className, name, descriptor);

  @override
  String toString() => 'JvmFieldReference($className.$name $descriptor)';
}

/// A resolved method reference: owning class, name, descriptor.
final class JvmMethodReference {
  const JvmMethodReference(
      {required this.className, required this.name, required this.descriptor});

  final String className;
  final String name;
  final String descriptor;

  @override
  bool operator ==(Object other) =>
      other is JvmMethodReference &&
      other.className == className &&
      other.name == name &&
      other.descriptor == descriptor;

  @override
  int get hashCode => Object.hash(className, name, descriptor);

  @override
  String toString() => 'JvmMethodReference($className.$name$descriptor)';
}

/// An unparsed attribute: name plus raw info bytes.
final class JvmAttributeInfo {
  const JvmAttributeInfo({required this.name, required this.info});

  final String name;
  final List<int> info;

  @override
  bool operator ==(Object other) =>
      other is JvmAttributeInfo &&
      other.name == name &&
      _listsEqual(other.info, info);

  @override
  int get hashCode => Object.hash(name, Object.hashAll(info));

  @override
  String toString() => 'JvmAttributeInfo($name, ${info.length} bytes)';
}

/// A parsed `Code` attribute.
final class JvmCodeAttribute {
  const JvmCodeAttribute(
      {required this.name,
      required this.maxStack,
      required this.maxLocals,
      required this.code,
      required this.nestedAttributes});

  final String name;
  final int maxStack;
  final int maxLocals;
  final List<int> code;
  final List<JvmAttributeInfo> nestedAttributes;

  @override
  bool operator ==(Object other) =>
      other is JvmCodeAttribute &&
      other.name == name &&
      other.maxStack == maxStack &&
      other.maxLocals == maxLocals &&
      _listsEqual(other.code, code) &&
      _listsEqual(other.nestedAttributes, nestedAttributes);

  @override
  int get hashCode => Object.hash(name, maxStack, maxLocals,
      Object.hashAll(code), Object.hashAll(nestedAttributes));

  @override
  String toString() =>
      'JvmCodeAttribute($name, stack=$maxStack, locals=$maxLocals, '
      '${code.length} bytes, ${nestedAttributes.length} nested)';
}

/// A method attribute: parsed `Code` or raw bytes.
sealed class JvmMethodAttribute {
  const JvmMethodAttribute();
}

/// A parsed `Code` method attribute.
final class MethodCode extends JvmMethodAttribute {
  const MethodCode(this.code);

  final JvmCodeAttribute code;

  @override
  bool operator ==(Object other) => other is MethodCode && other.code == code;

  @override
  int get hashCode => code.hashCode;

  @override
  String toString() => 'MethodCode($code)';
}

/// An unparsed (raw) method attribute.
final class MethodRaw extends JvmMethodAttribute {
  const MethodRaw(this.raw);

  final JvmAttributeInfo raw;

  @override
  bool operator ==(Object other) => other is MethodRaw && other.raw == raw;

  @override
  int get hashCode => raw.hashCode;

  @override
  String toString() => 'MethodRaw($raw)';
}

/// A `method_info` entry.
final class JvmMethodInfo {
  const JvmMethodInfo(
      {required this.accessFlags,
      required this.name,
      required this.descriptor,
      required this.attributes});

  final int accessFlags;
  final String name;
  final String descriptor;
  final List<JvmMethodAttribute> attributes;

  /// The first `Code` attribute, if any.
  JvmCodeAttribute? codeAttribute() {
    for (final attribute in attributes) {
      if (attribute is MethodCode) return attribute.code;
    }
    return null;
  }

  @override
  bool operator ==(Object other) =>
      other is JvmMethodInfo &&
      other.accessFlags == accessFlags &&
      other.name == name &&
      other.descriptor == descriptor &&
      _listsEqual(other.attributes, attributes);

  @override
  int get hashCode =>
      Object.hash(accessFlags, name, descriptor, Object.hashAll(attributes));

  @override
  String toString() => 'JvmMethodInfo($name$descriptor)';
}

/// A `field_info` entry — a declared field of the class.
final class JvmFieldInfo {
  const JvmFieldInfo(
      {required this.accessFlags,
      required this.name,
      required this.descriptor});

  final int accessFlags;
  final String name;
  final String descriptor;

  @override
  bool operator ==(Object other) =>
      other is JvmFieldInfo &&
      other.accessFlags == accessFlags &&
      other.name == name &&
      other.descriptor == descriptor;

  @override
  int get hashCode => Object.hash(accessFlags, name, descriptor);

  @override
  String toString() => 'JvmFieldInfo($name $descriptor)';
}

/// A parsed class file.
final class JvmClassFile {
  const JvmClassFile(
      {required this.version,
      required this.accessFlags,
      required this.thisClassName,
      required this.superClassName,
      required this.constantPool,
      required this.fields,
      required this.methods});

  final JvmClassVersion version;
  final int accessFlags;
  final String thisClassName;
  final String superClassName;

  /// The constant pool, indexed from 1; slot 0 and the upper half
  /// of wide (`Long`/`Double`) entries are `null`.
  final List<JvmConstantPoolEntry?> constantPool;
  final List<JvmFieldInfo> fields;
  final List<JvmMethodInfo> methods;

  /// The `Utf8` string at pool [index].
  String getUtf8(int index) {
    final entry = _entry(index);
    if (entry is CpUtf8) return entry.value;
    throw _error('Constant pool entry $index is not a UTF-8 string');
  }

  /// The class name behind the `Class` entry at pool [index].
  String resolveClassName(int index) {
    final entry = _entry(index);
    if (entry is CpClass) return getUtf8(entry.nameIndex);
    throw _error('Constant pool entry $index is not a Class entry');
  }

  /// The (name, descriptor) behind the `NameAndType` entry at [index].
  (String, String) resolveNameAndType(int index) {
    final entry = _entry(index);
    if (entry is CpNameAndType) {
      return (getUtf8(entry.nameIndex), getUtf8(entry.descriptorIndex));
    }
    throw _error('Constant pool entry $index is not a NameAndType entry');
  }

  /// The loadable constant at pool [index].
  ResolvedConstant resolveConstant(int index) {
    final entry = _entry(index);
    if (entry is CpUtf8) return ResolvedUtf8(entry.value);
    if (entry is CpInteger) return ResolvedInteger(entry.value);
    if (entry is CpLong) return ResolvedLong(entry.value);
    if (entry is CpDouble) return ResolvedDouble(entry.value);
    if (entry is CpString) {
      return ResolvedString(getUtf8(entry.stringIndex));
    }
    throw _error('Constant pool entry $index is not a loadable '
        'constant: ${entry._debug}');
  }

  /// The field reference at pool [index]. Resolution order mirrors
  /// the source: name-and-type first, so a bad member beats a bad
  /// class in error precedence.
  JvmFieldReference resolveFieldref(int index) {
    final entry = _entry(index);
    if (entry is CpFieldref) {
      final (name, descriptor) = resolveNameAndType(entry.nameAndTypeIndex);
      return JvmFieldReference(
          className: resolveClassName(entry.classIndex),
          name: name,
          descriptor: descriptor);
    }
    throw _error('Constant pool entry $index is not a Fieldref entry');
  }

  /// The method reference at pool [index] (same ordering note as
  /// [resolveFieldref]).
  JvmMethodReference resolveMethodref(int index) {
    final entry = _entry(index);
    if (entry is CpMethodref) {
      final (name, descriptor) = resolveNameAndType(entry.nameAndTypeIndex);
      return JvmMethodReference(
          className: resolveClassName(entry.classIndex),
          name: name,
          descriptor: descriptor);
    }
    throw _error('Constant pool entry $index is not a Methodref entry');
  }

  /// The first method named [name], optionally with [descriptor].
  JvmMethodInfo? findMethod(String name, [String? descriptor]) {
    for (final method in methods) {
      if (method.name == name &&
          (descriptor == null || descriptor == method.descriptor)) {
        return method;
      }
    }
    return null;
  }

  JvmConstantPoolEntry _entry(int index) {
    if (index <= 0 || index >= constantPool.length) {
      throw _error('Constant pool index $index is out of range');
    }
    final entry = constantPool[index];
    if (entry == null) {
      throw _error('Constant pool index $index points at a reserved wide slot');
    }
    return entry;
  }

  @override
  bool operator ==(Object other) =>
      other is JvmClassFile &&
      other.version == version &&
      other.accessFlags == accessFlags &&
      other.thisClassName == thisClassName &&
      other.superClassName == superClassName &&
      _listsEqual(other.constantPool, constantPool) &&
      _listsEqual(other.fields, fields) &&
      _listsEqual(other.methods, methods);

  @override
  int get hashCode => Object.hash(
      version,
      accessFlags,
      thisClassName,
      superClassName,
      Object.hashAll(constantPool),
      Object.hashAll(fields),
      Object.hashAll(methods));

  @override
  String toString() =>
      'JvmClassFile($thisClassName, ${methods.length} methods)';
}

/// A loadable constant, resolved from the pool.
sealed class ResolvedConstant {
  const ResolvedConstant();
}

/// A resolved `Utf8` constant.
final class ResolvedUtf8 extends ResolvedConstant {
  const ResolvedUtf8(this.value);

  final String value;

  @override
  bool operator ==(Object other) =>
      other is ResolvedUtf8 && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'ResolvedUtf8($value)';
}

/// A resolved `Integer` constant.
final class ResolvedInteger extends ResolvedConstant {
  const ResolvedInteger(this.value);

  /// The `i32` value.
  final int value;

  @override
  bool operator ==(Object other) =>
      other is ResolvedInteger && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'ResolvedInteger($value)';
}

/// A resolved `Long` constant.
final class ResolvedLong extends ResolvedConstant {
  const ResolvedLong(this.value);

  /// The `i64` value.
  final int value;

  @override
  bool operator ==(Object other) =>
      other is ResolvedLong && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'ResolvedLong($value)';
}

/// A resolved `Double` constant.
final class ResolvedDouble extends ResolvedConstant {
  const ResolvedDouble(this.value);

  final double value;

  @override
  bool operator ==(Object other) =>
      other is ResolvedDouble && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'ResolvedDouble($value)';
}

/// A resolved `String` constant.
final class ResolvedString extends ResolvedConstant {
  const ResolvedString(this.value);

  final String value;

  @override
  bool operator ==(Object other) =>
      other is ResolvedString && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'ResolvedString($value)';
}

/// Parameters for [buildMinimalClassFile]. The default values
/// mirror the source's `Default` impl (major 61, public super
/// class, public static method, `java/lang/Object` super).
final class BuildMinimalClassFileParams {
  const BuildMinimalClassFileParams(
      {this.className = '',
      this.methodName = '',
      this.descriptor = '',
      this.code = const [],
      this.maxStack = 0,
      this.maxLocals = 0,
      this.constants = const [],
      this.majorVersion = 61,
      this.minorVersion = 0,
      this.classAccessFlags = accPublic | accSuper,
      this.methodAccessFlags = accPublic | accStatic,
      this.superClassName = 'java/lang/Object'});

  final String className;
  final String methodName;
  final String descriptor;
  final List<int> code;
  final int maxStack;
  final int maxLocals;
  final List<MinimalClassConstant> constants;
  final int majorVersion;
  final int minorVersion;
  final int classAccessFlags;
  final int methodAccessFlags;
  final String superClassName;

  @override
  bool operator ==(Object other) =>
      other is BuildMinimalClassFileParams &&
      other.className == className &&
      other.methodName == methodName &&
      other.descriptor == descriptor &&
      _listsEqual(other.code, code) &&
      other.maxStack == maxStack &&
      other.maxLocals == maxLocals &&
      _listsEqual(other.constants, constants) &&
      other.majorVersion == majorVersion &&
      other.minorVersion == minorVersion &&
      other.classAccessFlags == classAccessFlags &&
      other.methodAccessFlags == methodAccessFlags &&
      other.superClassName == superClassName;

  @override
  int get hashCode => Object.hash(
      className,
      methodName,
      descriptor,
      Object.hashAll(code),
      maxStack,
      maxLocals,
      Object.hashAll(constants),
      majorVersion,
      minorVersion,
      classAccessFlags,
      methodAccessFlags,
      superClassName);

  @override
  String toString() => 'BuildMinimalClassFileParams($className.$methodName)';
}

/// An extra constant for the minimal class's pool.
sealed class MinimalClassConstant {
  const MinimalClassConstant();
}

/// An `Integer` pool constant.
final class IntegerConstant extends MinimalClassConstant {
  const IntegerConstant(this.value);

  /// The `i32` value.
  final int value;

  @override
  bool operator ==(Object other) =>
      other is IntegerConstant && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'IntegerConstant($value)';
}

/// A `String` pool constant.
final class StringConstant extends MinimalClassConstant {
  const StringConstant(this.value);

  final String value;

  @override
  bool operator ==(Object other) =>
      other is StringConstant && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'StringConstant($value)';
}

// ---------------------------------------------------------------------------
// Build
// ---------------------------------------------------------------------------

/// Throw a [RangeError] unless [v] fits `u16`.
void _checkU16(int v, String field) {
  if (v < 0 || v > 0xFFFF) {
    throw RangeError('$field $v outside the u16 range');
  }
}

/// Throw a [RangeError] unless [v] fits `i32`.
void _checkI32(int v, String field) {
  if (v < -0x80000000 || v > 0x7FFFFFFF) {
    throw RangeError('$field $v outside the i32 range');
  }
}

/// Throw a [RangeError] unless every byte is a `u8`.
void _checkBytes(List<int> bytes) {
  for (final b in bytes) {
    if (b < 0 || b > 255) {
      throw RangeError('byte $b outside the u8 range');
    }
  }
}

/// Build a minimal one-method class file.
///
/// Representability first: code bytes must be `u8`, versions /
/// flags / stack / locals must fit `u16`, and integer constants
/// must fit `i32` ([RangeError] otherwise, before any domain
/// check). Then the empty-name domain guards run, mirroring the
/// source order.
List<int> buildMinimalClassFile(BuildMinimalClassFileParams params) {
  _checkBytes(params.code);
  _checkU16(params.maxStack, 'maxStack');
  _checkU16(params.maxLocals, 'maxLocals');
  _checkU16(params.majorVersion, 'majorVersion');
  _checkU16(params.minorVersion, 'minorVersion');
  _checkU16(params.classAccessFlags, 'classAccessFlags');
  _checkU16(params.methodAccessFlags, 'methodAccessFlags');
  for (final constant in params.constants) {
    if (constant is IntegerConstant) {
      _checkI32(constant.value, 'constants[].value');
    }
  }

  if (params.className.isEmpty) {
    throw _error('class name must not be empty');
  }
  if (params.methodName.isEmpty) {
    throw _error('method name must not be empty');
  }
  if (params.descriptor.isEmpty) {
    throw _error('descriptor must not be empty');
  }

  final pool = _ConstantPoolBuilder();
  final thisClassIndex = pool.classRef(params.className);
  final superClassIndex = pool.classRef(params.superClassName.isEmpty
      ? 'java/lang/Object'
      : params.superClassName);
  final methodNameIndex = pool.utf8(params.methodName);
  final descriptorIndex = pool.utf8(params.descriptor);
  final codeNameIndex = pool.utf8('Code');

  for (final constant in params.constants) {
    if (constant is IntegerConstant) {
      pool.integer(constant.value);
    } else if (constant is StringConstant) {
      pool.string(constant.value);
    }
  }

  final codeBody = <int>[];
  _appendU2(codeBody, params.maxStack);
  _appendU2(codeBody, params.maxLocals);
  if (params.code.length > 0xFFFFFFFF) {
    throw _error('method code exceeds 4 GiB');
  }
  _appendU4(codeBody, params.code.length);
  codeBody.addAll(params.code);
  _appendU2(codeBody, 0); // exception_table_count
  _appendU2(codeBody, 0); // nested attributes_count

  final codeAttribute = <int>[];
  _appendU2(codeAttribute, codeNameIndex);
  if (codeBody.length > 0xFFFFFFFF) {
    throw _error('Code attribute exceeds 4 GiB');
  }
  _appendU4(codeAttribute, codeBody.length);
  codeAttribute.addAll(codeBody);

  final methodInfo = <int>[];
  _appendU2(methodInfo, params.methodAccessFlags);
  _appendU2(methodInfo, methodNameIndex);
  _appendU2(methodInfo, descriptorIndex);
  _appendU2(methodInfo, 1); // attributes_count
  methodInfo.addAll(codeAttribute);

  final out = <int>[];
  _appendU4(out, 0xCAFEBABE);
  _appendU2(out, params.minorVersion);
  _appendU2(out, params.majorVersion);
  if (pool.count() > 0xFFFF) {
    throw _error('constant pool exceeds u16 count');
  }
  _appendU2(out, pool.count());
  out.addAll(pool.encode());
  _appendU2(out, params.classAccessFlags);
  _appendU2(out, thisClassIndex);
  _appendU2(out, superClassIndex);
  _appendU2(out, 0); // interfaces_count
  _appendU2(out, 0); // fields_count
  _appendU2(out, 1); // methods_count
  out.addAll(methodInfo);
  _appendU2(out, 0); // class attributes_count
  return out;
}

void _appendU2(List<int> buffer, int value) {
  buffer.add((value >> 8) & 0xFF);
  buffer.add(value & 0xFF);
}

void _appendU4(List<int> buffer, int value) {
  buffer.add((value >> 24) & 0xFF);
  buffer.add((value >> 16) & 0xFF);
  buffer.add((value >> 8) & 0xFF);
  buffer.add(value & 0xFF);
}

void _appendI4(List<int> buffer, int value) {
  // Callers pre-check `i32`; the arithmetic shift keeps the bytes
  // exact for negatives.
  _appendU4(buffer, value & 0xFFFFFFFF);
}

/// Deduplicating constant-pool encoder, mirroring the source's
/// private `ConstantPoolBuilder` (keys, indices, and errors).
class _ConstantPoolBuilder {
  final List<List<int>> _entries = [];
  final Map<String, int> _keys = {};

  int count() => _entries.length + 1;

  List<int> encode() => [for (final entry in _entries) ...entry];

  int _add(String key, List<int> payload) {
    final hit = _keys[key];
    if (hit != null) return hit;
    _entries.add(payload);
    if (_entries.length > 0xFFFF) {
      throw _error('constant pool exceeds u16 count');
    }
    _keys[key] = _entries.length;
    return _entries.length;
  }

  int utf8(String value) {
    final encoded = convert.utf8.encode(value);
    if (encoded.length > 0xFFFF) {
      throw _error('UTF-8 constant ${_rustDebugStr(value)} '
          'exceeds 65535 bytes');
    }
    final payload = <int>[_constantUtf8];
    _appendU2(payload, encoded.length);
    payload.addAll(encoded);
    return _add('Utf8:$value', payload);
  }

  int integer(int value) {
    final payload = <int>[_constantInteger];
    _appendI4(payload, value);
    return _add('Integer:$value', payload);
  }

  int classRef(String value) {
    final nameIndex = utf8(value);
    final payload = <int>[_constantClass];
    _appendU2(payload, nameIndex);
    return _add('Class:$value', payload);
  }

  int string(String value) {
    final stringIndex = utf8(value);
    final payload = <int>[_constantString];
    _appendU2(payload, stringIndex);
    return _add('String:$value', payload);
  }

  /// A `Class` entry for `"java/lang/Object"` (the `anewarray`
  /// element class). Public-on-private, mirroring the source's
  /// `#[allow(dead_code)] pub` item on a private type: reachable
  /// only inside this library.
  int objectArrayClassRef() => classRef('java/lang/Object');
}

// ---------------------------------------------------------------------------
// Parse
// ---------------------------------------------------------------------------

/// Parse class-file [bytes] into a [JvmClassFile].
///
/// The parser is conservative: anything it does not understand is
/// a [ClassFileFormatError] whose message mirrors the source
/// verbatim. Input bytes outside 0–255 throw [RangeError], checked
/// first.
JvmClassFile parseClassFile(List<int> bytes) {
  _checkBytes(bytes);
  final r = _ClassReader(bytes);
  final magic = r.u4();
  if (magic != 0xCAFEBABE) {
    throw _error('Invalid class-file magic: expected 0xCAFEBABE, '
        'got 0x${magic.toRadixString(16).toUpperCase().padLeft(8, '0')}');
  }

  // The source reads minor first, then major.
  final minor = r.u2();
  final major = r.u2();
  final version = JvmClassVersion(major: major, minor: minor);

  final poolCount = r.u2();
  final pool = List<JvmConstantPoolEntry?>.filled(poolCount, null);
  var index = 1;
  while (index < poolCount) {
    final tag = r.u1();
    if (tag == _constantUtf8) {
      final length = r.u2();
      final payload = r.read(length);
      pool[index] = CpUtf8(_decodeModifiedUtf8(payload));
    } else if (tag == _constantInteger) {
      pool[index] = CpInteger(r.i4());
    } else if (tag == _constantLong) {
      pool[index] = CpLong(r.i8());
      index += 2;
      continue;
    } else if (tag == _constantDouble) {
      pool[index] = CpDouble(r.f8());
      index += 2;
      continue;
    } else if (tag == _constantClass) {
      pool[index] = CpClass(nameIndex: r.u2());
    } else if (tag == _constantString) {
      pool[index] = CpString(stringIndex: r.u2());
    } else if (tag == _constantFieldref) {
      final classIndex = r.u2();
      final natIndex = r.u2();
      pool[index] =
          CpFieldref(classIndex: classIndex, nameAndTypeIndex: natIndex);
    } else if (tag == _constantMethodref) {
      final classIndex = r.u2();
      final natIndex = r.u2();
      pool[index] =
          CpMethodref(classIndex: classIndex, nameAndTypeIndex: natIndex);
    } else if (tag == _constantNameAndType) {
      final nameIndex = r.u2();
      final descriptorIndex = r.u2();
      pool[index] =
          CpNameAndType(nameIndex: nameIndex, descriptorIndex: descriptorIndex);
    } else {
      throw _error('Unsupported constant-pool tag: $tag');
    }
    index += 1;
  }

  final accessFlags = r.u2();
  final thisClassIndex = r.u2();
  final superClassIndex = r.u2();
  final interfacesCount = r.u2();
  for (var k = 0; k < interfacesCount; k++) {
    r.u2();
  }

  final fieldsCount = r.u2();
  final fields = <JvmFieldInfo>[];
  for (var k = 0; k < fieldsCount; k++) {
    final fieldAccess = r.u2();
    final name = _poolUtf8(pool, r.u2());
    final descriptor = _poolUtf8(pool, r.u2());
    // Field attributes are skipped, never modelled.
    final fieldAttrCount = r.u2();
    for (var a = 0; a < fieldAttrCount; a++) {
      _parseAttribute(r, pool, false);
    }
    fields.add(JvmFieldInfo(
        accessFlags: fieldAccess, name: name, descriptor: descriptor));
  }

  final methodsCount = r.u2();
  final methods = <JvmMethodInfo>[];
  for (var k = 0; k < methodsCount; k++) {
    methods.add(_parseMethod(r, pool));
  }

  final classAttrCount = r.u2();
  for (var k = 0; k < classAttrCount; k++) {
    _parseAttribute(r, pool, false);
  }

  if (r.remaining() != 0) {
    throw _error('Trailing bytes after class-file parse: ${r.remaining()}');
  }

  final partial = JvmClassFile(
      version: version,
      accessFlags: accessFlags,
      thisClassName: '',
      superClassName: '',
      constantPool: pool,
      fields: fields,
      methods: methods);
  // This-class resolves before super-class, mirroring the source.
  final thisClassName = partial.resolveClassName(thisClassIndex);
  final superClassName = partial.resolveClassName(superClassIndex);
  return JvmClassFile(
      version: version,
      accessFlags: accessFlags,
      thisClassName: thisClassName,
      superClassName: superClassName,
      constantPool: pool,
      fields: fields,
      methods: methods);
}

JvmMethodInfo _parseMethod(_ClassReader r, List<JvmConstantPoolEntry?> pool) {
  final accessFlags = r.u2();
  final name = _poolUtf8(pool, r.u2());
  final descriptor = _poolUtf8(pool, r.u2());
  final attrCount = r.u2();
  final attributes = <JvmMethodAttribute>[];
  for (var k = 0; k < attrCount; k++) {
    attributes.add(_parseAttribute(r, pool, true));
  }
  return JvmMethodInfo(
      accessFlags: accessFlags,
      name: name,
      descriptor: descriptor,
      attributes: attributes);
}

JvmMethodAttribute _parseAttribute(
    _ClassReader r, List<JvmConstantPoolEntry?> pool, bool allowCode) {
  final name = _poolUtf8(pool, r.u2());
  // The source's `usize::try_from` on a `u32` length cannot fail on
  // 64-bit targets; the conversion is direct here with this proof.
  final attrLength = r.u4();
  if (name == 'Code' && allowCode) {
    final nested = _ClassReader(r.read(attrLength));
    final maxStack = nested.u2();
    final maxLocals = nested.u2();
    final codeLength = nested.u4();
    final code = nested.read(codeLength);
    final excCount = nested.u2();
    for (var k = 0; k < excCount; k++) {
      nested.read(8);
    }
    final nestedCount = nested.u2();
    final nestedAttributes = <JvmAttributeInfo>[];
    for (var k = 0; k < nestedCount; k++) {
      final attribute = _parseAttribute(nested, pool, false);
      if (attribute is MethodCode) {
        // Dead: `allowCode: false` never takes the `Code` arm, so a
        // nested parse cannot yield `MethodCode` — kept to mirror
        // the source (a nested "Code"-named attribute parses Raw).
        throw _error('nested Code attributes are not supported');
      }
      nestedAttributes.add((attribute as MethodRaw).raw);
    }
    if (nested.remaining() != 0) {
      throw _error('trailing bytes inside Code attribute');
    }
    return MethodCode(JvmCodeAttribute(
        name: name,
        maxStack: maxStack,
        maxLocals: maxLocals,
        code: code,
        nestedAttributes: nestedAttributes));
  }
  return MethodRaw(JvmAttributeInfo(name: name, info: r.read(attrLength)));
}

String _poolUtf8(List<JvmConstantPoolEntry?> pool, int index) {
  // NB: unlike `JvmClassFile._entry`, the source flattens a
  // missing index AND a reserved wide slot into one "out of range"
  // message here — mirrored exactly.
  final JvmConstantPoolEntry? entry =
      (index >= 0 && index < pool.length) ? pool[index] : null;
  if (entry == null) {
    throw _error('Constant pool entry $index is out of range');
  }
  if (entry is CpUtf8) return entry.value;
  throw _error('Constant pool entry $index is not a UTF-8 string');
}

// ---------------------------------------------------------------------------
// Modified UTF-8
// ---------------------------------------------------------------------------

/// Decode a `CONSTANT_Utf8` payload (JVMS §4.4.7): `C0 80` maps to
/// U+0000 first (a zero byte is illegal in the pool), then the
/// result must be standard UTF-8 — surrogate-encoded characters
/// are still refused. Invalid payloads throw with the source's
/// `Utf8Error`-derived text.
String _decodeModifiedUtf8(List<int> bytes) {
  var hasPair = false;
  for (var i = 0; i + 1 < bytes.length; i++) {
    if (bytes[i] == 0xC0 && bytes[i + 1] == 0x80) {
      hasPair = true;
      break;
    }
  }
  if (!hasPair) return _decodeUtf8(bytes);
  final standard = <int>[];
  var i = 0;
  while (i < bytes.length) {
    if (bytes[i] == 0xC0 && i + 1 < bytes.length && bytes[i + 1] == 0x80) {
      standard.add(0);
      i += 2;
    } else {
      standard.add(bytes[i]);
      i += 1;
    }
  }
  return _decodeUtf8(standard);
}

/// Decode standard UTF-8, throwing the source's `Utf8Error`
/// message shapes on failure. The (index, length) table below was
/// probe-verified against `std::str::from_utf8` case by case.
String _decodeUtf8(List<int> bytes) {
  final bad = _validateUtf8(bytes);
  if (bad != null) {
    final (int index, int? length) = bad;
    final inner = length == null
        ? 'incomplete utf-8 byte sequence from index $index'
        : 'invalid utf-8 sequence of $length bytes from index $index';
    throw _error('Invalid modified UTF-8 payload: $inner');
  }
  return convert.utf8.decode(bytes);
}

bool _isContinuation(int b) => b >= 0x80 && b <= 0xBF;

/// The first invalid position as (index, error length), or `null`
/// when valid. `error_len` mirrors Rust: bytes consumed in the
/// current scalar before the failure, or `null` when the input
/// ends mid-scalar.
(int, int?)? _validateUtf8(List<int> bytes) {
  var i = 0;
  while (i < bytes.length) {
    final b = bytes[i];
    if (b < 0x80) {
      i += 1;
      continue;
    }
    if (b < 0xC2) return (i, 1); // continuation byte, C0, or C1
    if (b < 0xE0) {
      if (i + 1 >= bytes.length) return (i, null);
      if (!_isContinuation(bytes[i + 1])) return (i, 1);
      i += 2;
      continue;
    }
    if (b < 0xF0) {
      final lo = b == 0xE0 ? 0xA0 : (b == 0xED ? 0x80 : 0x80);
      final hi = b == 0xE0 ? 0xBF : (b == 0xED ? 0x9F : 0xBF);
      if (i + 1 >= bytes.length) return (i, null);
      final c1 = bytes[i + 1];
      if (c1 < lo || c1 > hi) return (i, 1);
      if (i + 2 >= bytes.length) return (i, null);
      if (!_isContinuation(bytes[i + 2])) return (i, 2);
      i += 3;
      continue;
    }
    if (b < 0xF5) {
      final lo = b == 0xF0 ? 0x90 : 0x80;
      final hi = b == 0xF4 ? 0x8F : 0xBF;
      if (i + 1 >= bytes.length) return (i, null);
      final c1 = bytes[i + 1];
      if (c1 < lo || c1 > hi) return (i, 1);
      if (i + 2 >= bytes.length) return (i, null);
      if (!_isContinuation(bytes[i + 2])) return (i, 2);
      if (i + 3 >= bytes.length) return (i, null);
      if (!_isContinuation(bytes[i + 3])) return (i, 3);
      i += 4;
      continue;
    }
    return (i, 1); // F5-FF
  }
  return null;
}

// ---------------------------------------------------------------------------
// Debug-format mirrors (for message-identical errors)
// ---------------------------------------------------------------------------

/// Rust `{:?}` for `str`: double-quoted with `escape_debug`
/// escapes. Controls (including C1 and DEL) become `\u{h}`;
/// printable text passes through.
String _rustDebugStr(String value) {
  final sb = StringBuffer('"');
  for (final rune in value.runes) {
    if (rune == 0x09) {
      sb.write(r'\t');
    } else if (rune == 0x0A) {
      sb.write(r'\n');
    } else if (rune == 0x0D) {
      sb.write(r'\r');
    } else if (rune == 0x22) {
      sb.write(r'\"');
    } else if (rune == 0x5C) {
      sb.write(r'\\');
    } else if (rune < 0x20 || (rune >= 0x7F && rune <= 0x9F)) {
      sb.write('\\u{${rune.toRadixString(16)}}');
    } else {
      sb.writeCharCode(rune);
    }
  }
  sb.write('"');
  return sb.toString();
}

/// Rust `{:?}` for `f64`: shortest round-trip with `inf` (not
/// `Infinity`) and unpadded exponents.
String _rustDebugFloat(double value) {
  if (value.isNaN) return 'NaN';
  if (value == double.infinity) return 'inf';
  if (value == double.negativeInfinity) return '-inf';
  final s = value.toString();
  final e = s.indexOf('e');
  if (e < 0) return s;
  var exp = s.substring(e + 1);
  if (exp.startsWith('+')) exp = exp.substring(1);
  exp = exp.replaceFirst(RegExp('^(-?)0+'), r'$1');
  if (exp.isEmpty || exp == '-') exp = '${exp}0';
  return '${s.substring(0, e)}e$exp';
}

// ---------------------------------------------------------------------------
// Byte reader
// ---------------------------------------------------------------------------

/// Cursor over the input bytes; short reads throw with the
/// source's context strings verbatim.
class _ClassReader {
  _ClassReader(this._data) : _offset = 0;

  final List<int> _data;
  int _offset;

  int remaining() => _data.length - _offset;

  List<int> read(int length) {
    if (length > remaining()) {
      throw _error('Unexpected end of class file: need $length bytes, '
          'have ${remaining()}');
    }
    // End-address overflow is impossible: the guard above pins
    // `_offset + length <= _data.length` (the source's
    // `checked_add` arm, discharged by this proof).
    final out = _data.sublist(_offset, _offset + length);
    _offset += length;
    return out;
  }

  int u1() => read(1)[0];

  int u2() {
    final b = read(2);
    return (b[0] << 8) | b[1];
  }

  int u4() {
    final b = read(4);
    return (b[0] << 24) | (b[1] << 16) | (b[2] << 8) | b[3];
  }

  int i4() => u4().toSigned(32);

  int i8() {
    final b = read(8);
    var v = 0;
    for (final byte in b) {
      // 64-bit wraparound composes the sign bit exactly.
      v = (v << 8) | byte;
    }
    return v;
  }

  double f8() {
    final b = read(8);
    final view = ByteData(8);
    for (var i = 0; i < 8; i++) {
      view.setUint8(i, b[i]);
    }
    return view.getFloat64(0, Endian.big);
  }
}
