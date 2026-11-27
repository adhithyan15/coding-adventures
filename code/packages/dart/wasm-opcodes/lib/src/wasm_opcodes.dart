import 'package:coding_adventures_wasm_types/wasm_types.dart';

/// One single-byte opcode: everything a consumer needs to decode,
/// type-check, and execute one instruction.
class OpcodeInfo {
  const OpcodeInfo({
    required this.name,
    required this.opcode,
    required this.category,
    required this.immediates,
    required this.stackPop,
    required this.stackPush,
  });

  /// The canonical text name, e.g. `"i32.add"`.
  final String name;

  /// The opcode byte value (e.g. `0x6A`).
  final int opcode;

  /// Instruction group (e.g. `"numeric_i32"`).
  final String category;

  /// Names of immediate arguments following the opcode byte.
  final List<String> immediates;

  /// Values consumed from the operand stack.
  final int stackPop;

  /// Values produced onto the operand stack.
  final int stackPush;

  String get mnemonic => name;

  @override
  bool operator ==(Object other) =>
      other is OpcodeInfo &&
      other.name == name &&
      other.opcode == opcode &&
      other.category == category &&
      _stringListEquals(other.immediates, immediates) &&
      other.stackPop == stackPop &&
      other.stackPush == stackPush;

  @override
  int get hashCode => Object.hash(
      name, opcode, category, Object.hashAll(immediates), stackPop, stackPush);
}

bool _stringListEquals(List<String> a, List<String> b) {
  if (identical(a, b)) return true;
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// All single-byte opcodes, ordered by opcode byte.
const List<OpcodeInfo> wasmOpcodeTable = [
  OpcodeInfo(
      name: 'unreachable',
      opcode: 0x00,
      category: 'control',
      immediates: const [],
      stackPop: 0,
      stackPush: 0),
  OpcodeInfo(
      name: 'nop',
      opcode: 0x01,
      category: 'control',
      immediates: const [],
      stackPop: 0,
      stackPush: 0),
  OpcodeInfo(
      name: 'block',
      opcode: 0x02,
      category: 'control',
      immediates: const ['blocktype'],
      stackPop: 0,
      stackPush: 0),
  OpcodeInfo(
      name: 'loop',
      opcode: 0x03,
      category: 'control',
      immediates: const ['blocktype'],
      stackPop: 0,
      stackPush: 0),
  OpcodeInfo(
      name: 'if',
      opcode: 0x04,
      category: 'control',
      immediates: const ['blocktype'],
      stackPop: 1,
      stackPush: 0),
  OpcodeInfo(
      name: 'else',
      opcode: 0x05,
      category: 'control',
      immediates: const [],
      stackPop: 0,
      stackPush: 0),
  OpcodeInfo(
      name: 'throw',
      opcode: 0x08,
      category: 'control',
      immediates: const ['tagidx'],
      stackPop: 0,
      stackPush: 0),
  OpcodeInfo(
      name: 'throw_ref',
      opcode: 0x0A,
      category: 'control',
      immediates: const [],
      stackPop: 0,
      stackPush: 0),
  OpcodeInfo(
      name: 'end',
      opcode: 0x0B,
      category: 'control',
      immediates: const [],
      stackPop: 0,
      stackPush: 0),
  OpcodeInfo(
      name: 'br',
      opcode: 0x0C,
      category: 'control',
      immediates: const ['labelidx'],
      stackPop: 0,
      stackPush: 0),
  OpcodeInfo(
      name: 'br_if',
      opcode: 0x0D,
      category: 'control',
      immediates: const ['labelidx'],
      stackPop: 1,
      stackPush: 0),
  OpcodeInfo(
      name: 'br_table',
      opcode: 0x0E,
      category: 'control',
      immediates: const ['vec_labelidx'],
      stackPop: 1,
      stackPush: 0),
  OpcodeInfo(
      name: 'return',
      opcode: 0x0F,
      category: 'control',
      immediates: const [],
      stackPop: 0,
      stackPush: 0),
  OpcodeInfo(
      name: 'call',
      opcode: 0x10,
      category: 'control',
      immediates: const ['funcidx'],
      stackPop: 0,
      stackPush: 0),
  OpcodeInfo(
      name: 'call_indirect',
      opcode: 0x11,
      category: 'control',
      immediates: const ['typeidx', 'tableidx'],
      stackPop: 1,
      stackPush: 0),
  OpcodeInfo(
      name: 'return_call',
      opcode: 0x12,
      category: 'control',
      immediates: const ['funcidx'],
      stackPop: 0,
      stackPush: 0),
  OpcodeInfo(
      name: 'return_call_indirect',
      opcode: 0x13,
      category: 'control',
      immediates: const ['typeidx', 'tableidx'],
      stackPop: 1,
      stackPush: 0),
  OpcodeInfo(
      name: 'call_ref',
      opcode: 0x14,
      category: 'control',
      immediates: const ['typeidx'],
      stackPop: 1,
      stackPush: 0),
  OpcodeInfo(
      name: 'return_call_ref',
      opcode: 0x15,
      category: 'control',
      immediates: const ['typeidx'],
      stackPop: 1,
      stackPush: 0),
  OpcodeInfo(
      name: 'try_table',
      opcode: 0x1F,
      category: 'control',
      immediates: const [],
      stackPop: 0,
      stackPush: 0),
  OpcodeInfo(
      name: 'drop',
      opcode: 0x1A,
      category: 'parametric',
      immediates: const [],
      stackPop: 1,
      stackPush: 0),
  OpcodeInfo(
      name: 'select',
      opcode: 0x1B,
      category: 'parametric',
      immediates: const [],
      stackPop: 3,
      stackPush: 1),
  OpcodeInfo(
      name: 'select_t',
      opcode: 0x1C,
      category: 'parametric',
      immediates: const ['vec_valtype'],
      stackPop: 3,
      stackPush: 1),
  OpcodeInfo(
      name: 'local.get',
      opcode: 0x20,
      category: 'variable',
      immediates: const ['localidx'],
      stackPop: 0,
      stackPush: 1),
  OpcodeInfo(
      name: 'local.set',
      opcode: 0x21,
      category: 'variable',
      immediates: const ['localidx'],
      stackPop: 1,
      stackPush: 0),
  OpcodeInfo(
      name: 'local.tee',
      opcode: 0x22,
      category: 'variable',
      immediates: const ['localidx'],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'global.get',
      opcode: 0x23,
      category: 'variable',
      immediates: const ['globalidx'],
      stackPop: 0,
      stackPush: 1),
  OpcodeInfo(
      name: 'global.set',
      opcode: 0x24,
      category: 'variable',
      immediates: const ['globalidx'],
      stackPop: 1,
      stackPush: 0),
  OpcodeInfo(
      name: 'table.get',
      opcode: 0x25,
      category: 'table',
      immediates: const ['tableidx'],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'table.set',
      opcode: 0x26,
      category: 'table',
      immediates: const ['tableidx'],
      stackPop: 2,
      stackPush: 0),
  OpcodeInfo(
      name: 'i32.load',
      opcode: 0x28,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.load',
      opcode: 0x29,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.load',
      opcode: 0x2A,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.load',
      opcode: 0x2B,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.load8_s',
      opcode: 0x2C,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.load8_u',
      opcode: 0x2D,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.load16_s',
      opcode: 0x2E,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.load16_u',
      opcode: 0x2F,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.load8_s',
      opcode: 0x30,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.load8_u',
      opcode: 0x31,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.load16_s',
      opcode: 0x32,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.load16_u',
      opcode: 0x33,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.load32_s',
      opcode: 0x34,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.load32_u',
      opcode: 0x35,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.store',
      opcode: 0x36,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 2,
      stackPush: 0),
  OpcodeInfo(
      name: 'i64.store',
      opcode: 0x37,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 2,
      stackPush: 0),
  OpcodeInfo(
      name: 'f32.store',
      opcode: 0x38,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 2,
      stackPush: 0),
  OpcodeInfo(
      name: 'f64.store',
      opcode: 0x39,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 2,
      stackPush: 0),
  OpcodeInfo(
      name: 'i32.store8',
      opcode: 0x3A,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 2,
      stackPush: 0),
  OpcodeInfo(
      name: 'i32.store16',
      opcode: 0x3B,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 2,
      stackPush: 0),
  OpcodeInfo(
      name: 'i64.store8',
      opcode: 0x3C,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 2,
      stackPush: 0),
  OpcodeInfo(
      name: 'i64.store16',
      opcode: 0x3D,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 2,
      stackPush: 0),
  OpcodeInfo(
      name: 'i64.store32',
      opcode: 0x3E,
      category: 'memory',
      immediates: const ['memarg'],
      stackPop: 2,
      stackPush: 0),
  OpcodeInfo(
      name: 'memory.size',
      opcode: 0x3F,
      category: 'memory',
      immediates: const ['memidx'],
      stackPop: 0,
      stackPush: 1),
  OpcodeInfo(
      name: 'memory.grow',
      opcode: 0x40,
      category: 'memory',
      immediates: const ['memidx'],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.const',
      opcode: 0x41,
      category: 'numeric_i32',
      immediates: const ['i32'],
      stackPop: 0,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.eqz',
      opcode: 0x45,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.eq',
      opcode: 0x46,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.ne',
      opcode: 0x47,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.lt_s',
      opcode: 0x48,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.lt_u',
      opcode: 0x49,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.gt_s',
      opcode: 0x4A,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.gt_u',
      opcode: 0x4B,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.le_s',
      opcode: 0x4C,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.le_u',
      opcode: 0x4D,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.ge_s',
      opcode: 0x4E,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.ge_u',
      opcode: 0x4F,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.clz',
      opcode: 0x67,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.ctz',
      opcode: 0x68,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.popcnt',
      opcode: 0x69,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.add',
      opcode: 0x6A,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.sub',
      opcode: 0x6B,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.mul',
      opcode: 0x6C,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.div_s',
      opcode: 0x6D,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.div_u',
      opcode: 0x6E,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.rem_s',
      opcode: 0x6F,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.rem_u',
      opcode: 0x70,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.and',
      opcode: 0x71,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.or',
      opcode: 0x72,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.xor',
      opcode: 0x73,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.shl',
      opcode: 0x74,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.shr_s',
      opcode: 0x75,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.shr_u',
      opcode: 0x76,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.rotl',
      opcode: 0x77,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.rotr',
      opcode: 0x78,
      category: 'numeric_i32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.const',
      opcode: 0x42,
      category: 'numeric_i64',
      immediates: const ['i64'],
      stackPop: 0,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.eqz',
      opcode: 0x50,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.eq',
      opcode: 0x51,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.ne',
      opcode: 0x52,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.lt_s',
      opcode: 0x53,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.lt_u',
      opcode: 0x54,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.gt_s',
      opcode: 0x55,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.gt_u',
      opcode: 0x56,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.le_s',
      opcode: 0x57,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.le_u',
      opcode: 0x58,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.ge_s',
      opcode: 0x59,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.ge_u',
      opcode: 0x5A,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.clz',
      opcode: 0x79,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.ctz',
      opcode: 0x7A,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.popcnt',
      opcode: 0x7B,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.add',
      opcode: 0x7C,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.sub',
      opcode: 0x7D,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.mul',
      opcode: 0x7E,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.div_s',
      opcode: 0x7F,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.div_u',
      opcode: 0x80,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.rem_s',
      opcode: 0x81,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.rem_u',
      opcode: 0x82,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.and',
      opcode: 0x83,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.or',
      opcode: 0x84,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.xor',
      opcode: 0x85,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.shl',
      opcode: 0x86,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.shr_s',
      opcode: 0x87,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.shr_u',
      opcode: 0x88,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.rotl',
      opcode: 0x89,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.rotr',
      opcode: 0x8A,
      category: 'numeric_i64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.const',
      opcode: 0x43,
      category: 'numeric_f32',
      immediates: const ['f32'],
      stackPop: 0,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.eq',
      opcode: 0x5B,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.ne',
      opcode: 0x5C,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.lt',
      opcode: 0x5D,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.gt',
      opcode: 0x5E,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.le',
      opcode: 0x5F,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.ge',
      opcode: 0x60,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.abs',
      opcode: 0x8B,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.neg',
      opcode: 0x8C,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.ceil',
      opcode: 0x8D,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.floor',
      opcode: 0x8E,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.trunc',
      opcode: 0x8F,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.nearest',
      opcode: 0x90,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.sqrt',
      opcode: 0x91,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.add',
      opcode: 0x92,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.sub',
      opcode: 0x93,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.mul',
      opcode: 0x94,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.div',
      opcode: 0x95,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.min',
      opcode: 0x96,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.max',
      opcode: 0x97,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.copysign',
      opcode: 0x98,
      category: 'numeric_f32',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.const',
      opcode: 0x44,
      category: 'numeric_f64',
      immediates: const ['f64'],
      stackPop: 0,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.eq',
      opcode: 0x61,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.ne',
      opcode: 0x62,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.lt',
      opcode: 0x63,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.gt',
      opcode: 0x64,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.le',
      opcode: 0x65,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.ge',
      opcode: 0x66,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.abs',
      opcode: 0x99,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.neg',
      opcode: 0x9A,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.ceil',
      opcode: 0x9B,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.floor',
      opcode: 0x9C,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.trunc',
      opcode: 0x9D,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.nearest',
      opcode: 0x9E,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.sqrt',
      opcode: 0x9F,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.add',
      opcode: 0xA0,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.sub',
      opcode: 0xA1,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.mul',
      opcode: 0xA2,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.div',
      opcode: 0xA3,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.min',
      opcode: 0xA4,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.max',
      opcode: 0xA5,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.copysign',
      opcode: 0xA6,
      category: 'numeric_f64',
      immediates: const [],
      stackPop: 2,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.wrap_i64',
      opcode: 0xA7,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.trunc_f32_s',
      opcode: 0xA8,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.trunc_f32_u',
      opcode: 0xA9,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.trunc_f64_s',
      opcode: 0xAA,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.trunc_f64_u',
      opcode: 0xAB,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.extend_i32_s',
      opcode: 0xAC,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.extend_i32_u',
      opcode: 0xAD,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.trunc_f32_s',
      opcode: 0xAE,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.trunc_f32_u',
      opcode: 0xAF,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.trunc_f64_s',
      opcode: 0xB0,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.trunc_f64_u',
      opcode: 0xB1,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.convert_i32_s',
      opcode: 0xB2,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.convert_i32_u',
      opcode: 0xB3,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.convert_i64_s',
      opcode: 0xB4,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.convert_i64_u',
      opcode: 0xB5,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.demote_f64',
      opcode: 0xB6,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.convert_i32_s',
      opcode: 0xB7,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.convert_i32_u',
      opcode: 0xB8,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.convert_i64_s',
      opcode: 0xB9,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.convert_i64_u',
      opcode: 0xBA,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.promote_f32',
      opcode: 0xBB,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.reinterpret_f32',
      opcode: 0xBC,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.reinterpret_f64',
      opcode: 0xBD,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f32.reinterpret_i32',
      opcode: 0xBE,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'f64.reinterpret_i64',
      opcode: 0xBF,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.extend8_s',
      opcode: 0xC0,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i32.extend16_s',
      opcode: 0xC1,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.extend8_s',
      opcode: 0xC2,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.extend16_s',
      opcode: 0xC3,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'i64.extend32_s',
      opcode: 0xC4,
      category: 'conversion',
      immediates: const [],
      stackPop: 1,
      stackPush: 1),
  OpcodeInfo(
      name: 'ref.func',
      opcode: 0xD2,
      category: 'reference',
      immediates: const ['funcidx'],
      stackPop: 0,
      stackPush: 1),
];

/// Opcode lookup by byte value.
final Map<int, OpcodeInfo> wasmOpcodesByCode =
    Map<int, OpcodeInfo>.unmodifiable({
  for (final opcode in wasmOpcodeTable) opcode.opcode: opcode,
});

/// Opcode lookup by canonical text name.
final Map<String, OpcodeInfo> wasmOpcodesByName =
    Map<String, OpcodeInfo>.unmodifiable({
  for (final opcode in wasmOpcodeTable) opcode.name: opcode,
});

/// Look up an opcode by its byte value (`null` for gaps).
OpcodeInfo? getOpcode(int byte) => wasmOpcodesByCode[byte];

/// Look up an opcode by canonical text name (`null` if unknown).
OpcodeInfo? getOpcodeByName(String name) => wasmOpcodesByName[name];

/// Look up an opcode by its byte value (`null` for gaps).
OpcodeInfo? opcodeByCode(int code) => wasmOpcodesByCode[code];

/// What an [AtomicOpInfo] entry does at execution time.
enum AtomicOpKind {
  load,
  store,
  rmw,
  cmpxchg,
  fence,
  notify,
  wait,
}

/// One `0xFE`-prefixed atomic instruction.
class AtomicOpInfo {
  const AtomicOpInfo({
    required this.name,
    required this.subOpcode,
    required this.kind,
    required this.valueType,
    required this.naturalAlign,
  });

  /// The canonical text name, e.g. `"i32.atomic.load"`.
  final String name;

  /// The sub-opcode byte (after the `0xFE` prefix).
  final int subOpcode;
  final AtomicOpKind kind;

  /// The value type loaded/stored/read/written; `null` for fence.
  final ValueType? valueType;

  /// Required natural alignment in bytes (`0` for fence).
  final int naturalAlign;

  @override
  bool operator ==(Object other) =>
      other is AtomicOpInfo &&
      other.name == name &&
      other.subOpcode == subOpcode &&
      other.kind == kind &&
      other.valueType == valueType &&
      other.naturalAlign == naturalAlign;

  @override
  int get hashCode =>
      Object.hash(name, subOpcode, kind, valueType, naturalAlign);
}

/// All atomic opcodes.
const List<AtomicOpInfo> wasmAtomicTable = [
  AtomicOpInfo(
      name: 'memory.atomic.notify',
      subOpcode: 0x00,
      kind: AtomicOpKind.notify,
      valueType: null,
      naturalAlign: 4),
  AtomicOpInfo(
      name: 'memory.atomic.wait32',
      subOpcode: 0x01,
      kind: AtomicOpKind.wait,
      valueType: ValueType.i32,
      naturalAlign: 4),
  AtomicOpInfo(
      name: 'memory.atomic.wait64',
      subOpcode: 0x02,
      kind: AtomicOpKind.wait,
      valueType: ValueType.i64,
      naturalAlign: 8),
  AtomicOpInfo(
      name: 'atomic.fence',
      subOpcode: 0x03,
      kind: AtomicOpKind.fence,
      valueType: null,
      naturalAlign: 0),
  AtomicOpInfo(
      name: 'i32.atomic.load',
      subOpcode: 0x10,
      kind: AtomicOpKind.load,
      valueType: ValueType.i32,
      naturalAlign: 4),
  AtomicOpInfo(
      name: 'i64.atomic.load',
      subOpcode: 0x11,
      kind: AtomicOpKind.load,
      valueType: ValueType.i64,
      naturalAlign: 8),
  AtomicOpInfo(
      name: 'i32.atomic.load8_u',
      subOpcode: 0x12,
      kind: AtomicOpKind.load,
      valueType: ValueType.i32,
      naturalAlign: 1),
  AtomicOpInfo(
      name: 'i32.atomic.load16_u',
      subOpcode: 0x13,
      kind: AtomicOpKind.load,
      valueType: ValueType.i32,
      naturalAlign: 2),
  AtomicOpInfo(
      name: 'i64.atomic.load8_u',
      subOpcode: 0x14,
      kind: AtomicOpKind.load,
      valueType: ValueType.i64,
      naturalAlign: 1),
  AtomicOpInfo(
      name: 'i64.atomic.load16_u',
      subOpcode: 0x15,
      kind: AtomicOpKind.load,
      valueType: ValueType.i64,
      naturalAlign: 2),
  AtomicOpInfo(
      name: 'i64.atomic.load32_u',
      subOpcode: 0x16,
      kind: AtomicOpKind.load,
      valueType: ValueType.i64,
      naturalAlign: 4),
  AtomicOpInfo(
      name: 'i32.atomic.store',
      subOpcode: 0x17,
      kind: AtomicOpKind.store,
      valueType: ValueType.i32,
      naturalAlign: 4),
  AtomicOpInfo(
      name: 'i64.atomic.store',
      subOpcode: 0x18,
      kind: AtomicOpKind.store,
      valueType: ValueType.i64,
      naturalAlign: 8),
  AtomicOpInfo(
      name: 'i32.atomic.store8',
      subOpcode: 0x19,
      kind: AtomicOpKind.store,
      valueType: ValueType.i32,
      naturalAlign: 1),
  AtomicOpInfo(
      name: 'i32.atomic.store16',
      subOpcode: 0x1A,
      kind: AtomicOpKind.store,
      valueType: ValueType.i32,
      naturalAlign: 2),
  AtomicOpInfo(
      name: 'i64.atomic.store8',
      subOpcode: 0x1B,
      kind: AtomicOpKind.store,
      valueType: ValueType.i64,
      naturalAlign: 1),
  AtomicOpInfo(
      name: 'i64.atomic.store16',
      subOpcode: 0x1C,
      kind: AtomicOpKind.store,
      valueType: ValueType.i64,
      naturalAlign: 2),
  AtomicOpInfo(
      name: 'i64.atomic.store32',
      subOpcode: 0x1D,
      kind: AtomicOpKind.store,
      valueType: ValueType.i64,
      naturalAlign: 4),
  AtomicOpInfo(
      name: 'i32.atomic.rmw.add',
      subOpcode: 0x1E,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i32,
      naturalAlign: 4),
  AtomicOpInfo(
      name: 'i64.atomic.rmw.add',
      subOpcode: 0x1F,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 8),
  AtomicOpInfo(
      name: 'i32.atomic.rmw8.add_u',
      subOpcode: 0x20,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i32,
      naturalAlign: 1),
  AtomicOpInfo(
      name: 'i32.atomic.rmw16.add_u',
      subOpcode: 0x21,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i32,
      naturalAlign: 2),
  AtomicOpInfo(
      name: 'i64.atomic.rmw8.add_u',
      subOpcode: 0x22,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 1),
  AtomicOpInfo(
      name: 'i64.atomic.rmw16.add_u',
      subOpcode: 0x23,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 2),
  AtomicOpInfo(
      name: 'i64.atomic.rmw32.add_u',
      subOpcode: 0x24,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 4),
  AtomicOpInfo(
      name: 'i32.atomic.rmw.sub',
      subOpcode: 0x25,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i32,
      naturalAlign: 4),
  AtomicOpInfo(
      name: 'i64.atomic.rmw.sub',
      subOpcode: 0x26,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 8),
  AtomicOpInfo(
      name: 'i32.atomic.rmw8.sub_u',
      subOpcode: 0x27,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i32,
      naturalAlign: 1),
  AtomicOpInfo(
      name: 'i32.atomic.rmw16.sub_u',
      subOpcode: 0x28,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i32,
      naturalAlign: 2),
  AtomicOpInfo(
      name: 'i64.atomic.rmw8.sub_u',
      subOpcode: 0x29,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 1),
  AtomicOpInfo(
      name: 'i64.atomic.rmw16.sub_u',
      subOpcode: 0x2A,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 2),
  AtomicOpInfo(
      name: 'i64.atomic.rmw32.sub_u',
      subOpcode: 0x2B,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 4),
  AtomicOpInfo(
      name: 'i32.atomic.rmw.and',
      subOpcode: 0x2C,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i32,
      naturalAlign: 4),
  AtomicOpInfo(
      name: 'i64.atomic.rmw.and',
      subOpcode: 0x2D,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 8),
  AtomicOpInfo(
      name: 'i32.atomic.rmw8.and_u',
      subOpcode: 0x2E,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i32,
      naturalAlign: 1),
  AtomicOpInfo(
      name: 'i32.atomic.rmw16.and_u',
      subOpcode: 0x2F,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i32,
      naturalAlign: 2),
  AtomicOpInfo(
      name: 'i64.atomic.rmw8.and_u',
      subOpcode: 0x30,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 1),
  AtomicOpInfo(
      name: 'i64.atomic.rmw16.and_u',
      subOpcode: 0x31,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 2),
  AtomicOpInfo(
      name: 'i64.atomic.rmw32.and_u',
      subOpcode: 0x32,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 4),
  AtomicOpInfo(
      name: 'i32.atomic.rmw.or',
      subOpcode: 0x33,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i32,
      naturalAlign: 4),
  AtomicOpInfo(
      name: 'i64.atomic.rmw.or',
      subOpcode: 0x34,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 8),
  AtomicOpInfo(
      name: 'i32.atomic.rmw8.or_u',
      subOpcode: 0x35,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i32,
      naturalAlign: 1),
  AtomicOpInfo(
      name: 'i32.atomic.rmw16.or_u',
      subOpcode: 0x36,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i32,
      naturalAlign: 2),
  AtomicOpInfo(
      name: 'i64.atomic.rmw8.or_u',
      subOpcode: 0x37,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 1),
  AtomicOpInfo(
      name: 'i64.atomic.rmw16.or_u',
      subOpcode: 0x38,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 2),
  AtomicOpInfo(
      name: 'i64.atomic.rmw32.or_u',
      subOpcode: 0x39,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 4),
  AtomicOpInfo(
      name: 'i32.atomic.rmw.xor',
      subOpcode: 0x3A,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i32,
      naturalAlign: 4),
  AtomicOpInfo(
      name: 'i64.atomic.rmw.xor',
      subOpcode: 0x3B,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 8),
  AtomicOpInfo(
      name: 'i32.atomic.rmw8.xor_u',
      subOpcode: 0x3C,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i32,
      naturalAlign: 1),
  AtomicOpInfo(
      name: 'i32.atomic.rmw16.xor_u',
      subOpcode: 0x3D,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i32,
      naturalAlign: 2),
  AtomicOpInfo(
      name: 'i64.atomic.rmw8.xor_u',
      subOpcode: 0x3E,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 1),
  AtomicOpInfo(
      name: 'i64.atomic.rmw16.xor_u',
      subOpcode: 0x3F,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 2),
  AtomicOpInfo(
      name: 'i64.atomic.rmw32.xor_u',
      subOpcode: 0x40,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 4),
  AtomicOpInfo(
      name: 'i32.atomic.rmw.xchg',
      subOpcode: 0x41,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i32,
      naturalAlign: 4),
  AtomicOpInfo(
      name: 'i64.atomic.rmw.xchg',
      subOpcode: 0x42,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 8),
  AtomicOpInfo(
      name: 'i32.atomic.rmw8.xchg_u',
      subOpcode: 0x43,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i32,
      naturalAlign: 1),
  AtomicOpInfo(
      name: 'i32.atomic.rmw16.xchg_u',
      subOpcode: 0x44,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i32,
      naturalAlign: 2),
  AtomicOpInfo(
      name: 'i64.atomic.rmw8.xchg_u',
      subOpcode: 0x45,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 1),
  AtomicOpInfo(
      name: 'i64.atomic.rmw16.xchg_u',
      subOpcode: 0x46,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 2),
  AtomicOpInfo(
      name: 'i64.atomic.rmw32.xchg_u',
      subOpcode: 0x47,
      kind: AtomicOpKind.rmw,
      valueType: ValueType.i64,
      naturalAlign: 4),
  AtomicOpInfo(
      name: 'i32.atomic.rmw.cmpxchg',
      subOpcode: 0x48,
      kind: AtomicOpKind.cmpxchg,
      valueType: ValueType.i32,
      naturalAlign: 4),
  AtomicOpInfo(
      name: 'i64.atomic.rmw.cmpxchg',
      subOpcode: 0x49,
      kind: AtomicOpKind.cmpxchg,
      valueType: ValueType.i64,
      naturalAlign: 8),
  AtomicOpInfo(
      name: 'i32.atomic.rmw8.cmpxchg_u',
      subOpcode: 0x4A,
      kind: AtomicOpKind.cmpxchg,
      valueType: ValueType.i32,
      naturalAlign: 1),
  AtomicOpInfo(
      name: 'i32.atomic.rmw16.cmpxchg_u',
      subOpcode: 0x4B,
      kind: AtomicOpKind.cmpxchg,
      valueType: ValueType.i32,
      naturalAlign: 2),
  AtomicOpInfo(
      name: 'i64.atomic.rmw8.cmpxchg_u',
      subOpcode: 0x4C,
      kind: AtomicOpKind.cmpxchg,
      valueType: ValueType.i64,
      naturalAlign: 1),
  AtomicOpInfo(
      name: 'i64.atomic.rmw16.cmpxchg_u',
      subOpcode: 0x4D,
      kind: AtomicOpKind.cmpxchg,
      valueType: ValueType.i64,
      naturalAlign: 2),
  AtomicOpInfo(
      name: 'i64.atomic.rmw32.cmpxchg_u',
      subOpcode: 0x4E,
      kind: AtomicOpKind.cmpxchg,
      valueType: ValueType.i64,
      naturalAlign: 4),
];

/// Atomic lookup by sub-opcode byte.
final Map<int, AtomicOpInfo> wasmAtomicsByCode =
    Map<int, AtomicOpInfo>.unmodifiable({
  for (final op in wasmAtomicTable) op.subOpcode: op,
});

/// Atomic lookup by canonical text name.
final Map<String, AtomicOpInfo> wasmAtomicsByName =
    Map<String, AtomicOpInfo>.unmodifiable({
  for (final op in wasmAtomicTable) op.name: op,
});

/// Look up an atomic op by sub-opcode byte.
AtomicOpInfo? getAtomicOp(int subOpcode) => wasmAtomicsByCode[subOpcode];

/// Look up an atomic op by canonical text name.
AtomicOpInfo? getAtomicOpByName(String name) => wasmAtomicsByName[name];

/// What a [SimdOpInfo] entry does at execution time.
enum SimdOpKind {
  v128Const,
  splat,
  add,
  eq,
  ne,
  ltS,
  ltU,
  gtS,
  gtU,
  leS,
  leU,
  geS,
  geU,
  sub,
  mul,
  neg,
  abs,
  minS,
  minU,
  maxS,
  maxU,
  extractLane,
  extaddPairwiseI16x8S,
  extaddPairwiseI16x8U,
  dotI16x8S,
  extmulLowI16x8S,
  extmulHighI16x8S,
  extmulLowI16x8U,
  extmulHighI16x8U,
  addI8x16,
  subI8x16,
  negI8x16,
  addI16x8,
  subI16x8,
  mulI16x8,
  negI16x8,
  eqI16x8,
  neI16x8,
  ltSI16x8,
  ltUI16x8,
  gtSI16x8,
  gtUI16x8,
  leSI16x8,
  leUI16x8,
  geSI16x8,
  geUI16x8,
  eqI8x16,
  neI8x16,
  ltSI8x16,
  ltUI8x16,
  gtSI8x16,
  gtUI8x16,
  leSI8x16,
  leUI8x16,
  geSI8x16,
  geUI8x16,
  absI8x16,
  popcntI8x16,
  minSI8x16,
  minUI8x16,
  maxSI8x16,
  maxUI8x16,
  avgrUI8x16,
  absI16x8,
  minSI16x8,
  minUI16x8,
  maxSI16x8,
  maxUI16x8,
  avgrUI16x8,
  extaddPairwiseI8x16S,
  extaddPairwiseI8x16U,
  extmulLowI8x16S,
  extmulHighI8x16S,
  extmulLowI8x16U,
  extmulHighI8x16U,
  not,
  and,
  andNot,
  or,
  xor,
  bitselect,
  anyTrue,
  allTrueI8x16,
  allTrueI16x8,
  allTrueI32x4,
  allTrueI64x2,
  bitmaskI8x16,
  bitmaskI16x8,
  bitmaskI32x4,
  bitmaskI64x2,
  absI64x2,
  negI64x2,
  addI64x2,
  subI64x2,
  mulI64x2,
  eqI64x2,
  neI64x2,
  ltSI64x2,
  gtSI64x2,
  leSI64x2,
  geSI64x2,
  shlI8x16,
  shrSI8x16,
  shrUI8x16,
  shlI16x8,
  shrSI16x8,
  shrUI16x8,
  shlI32x4,
  shrSI32x4,
  shrUI32x4,
  shlI64x2,
  shrSI64x2,
  shrUI64x2,
  load,
  store,
  splatI8x16,
  splatI16x8,
  splatI64x2,
  splatF32x4,
  splatF64x2,
  swizzle,
  shuffle,
  extractLaneI8x16S,
  extractLaneI8x16U,
  replaceLaneI8x16,
  extractLaneI16x8S,
  extractLaneI16x8U,
  replaceLaneI16x8,
  replaceLaneI32x4,
  extractLaneI64x2,
  replaceLaneI64x2,
  extractLaneF32x4,
  replaceLaneF32x4,
  extractLaneF64x2,
  replaceLaneF64x2,
  absF32x4,
  mulF32x4,
  minF32x4,
  negF32x4,
  sqrtF32x4,
  addF32x4,
  subF32x4,
  divF32x4,
  truncSatF32x4S,
  truncSatF32x4U,
  convertI32x4S,
  convertI32x4U,
  extmulLowI64x2S,
  extmulHighI64x2S,
  extmulLowI64x2U,
  extmulHighI64x2U,
  q15mulrSatI16x8S,
  truncSatF64x2SZero,
  truncSatF64x2UZero,
  extendLowI8x16S,
  extendHighI8x16S,
  extendLowI8x16U,
  extendHighI8x16U,
  extendLowI16x8S,
  extendHighI16x8S,
  extendLowI16x8U,
  extendHighI16x8U,
  extendLowI32x4S,
  extendHighI32x4S,
  extendLowI32x4U,
  extendHighI32x4U,
  narrowI16x8S,
  narrowI16x8U,
  narrowI32x4S,
  narrowI32x4U,
  demoteF64x2Zero,
  promoteLowF32x4,
  convertLowI32x4S,
  convertLowI32x4U,
  eqF32x4,
  neF32x4,
  ltF32x4,
  gtF32x4,
  leF32x4,
  geF32x4,
  negF64x2,
  sqrtF64x2,
  addF64x2,
  subF64x2,
  mulF64x2,
  divF64x2,
  eqF64x2,
  neF64x2,
  ltF64x2,
  gtF64x2,
  leF64x2,
  geF64x2,
  addSatI8x16S,
  addSatI8x16U,
  subSatI8x16S,
  subSatI8x16U,
  addSatI16x8S,
  addSatI16x8U,
  subSatI16x8S,
  subSatI16x8U,
  maxF32x4,
  pminF32x4,
  pmaxF32x4,
  absF64x2,
  minF64x2,
  maxF64x2,
  pminF64x2,
  pmaxF64x2,
  ceilF32x4,
  floorF32x4,
  truncF32x4,
  nearestF32x4,
  ceilF64x2,
  floorF64x2,
  truncF64x2,
  nearestF64x2,
  load8Splat,
  load16Splat,
  load32Splat,
  load64Splat,
  load32Zero,
  load64Zero,
  load8x8S,
  load8x8U,
  load16x4S,
  load16x4U,
  load32x2S,
  load32x2U,
  load8Lane,
  store8Lane,
  load16Lane,
  store16Lane,
  load32Lane,
  store32Lane,
  load64Lane,
  store64Lane,
  relaxedSwizzle,
  relaxedQ15mulrI16x8S,
  relaxedMinF32x4,
  relaxedMaxF32x4,
  relaxedMinF64x2,
  relaxedMaxF64x2,
  relaxedLaneselectI8x16,
  relaxedLaneselectI16x8,
  relaxedLaneselectI32x4,
  relaxedLaneselectI64x2,
  relaxedMaddF32x4,
  relaxedNmaddF32x4,
  relaxedMaddF64x2,
  relaxedNmaddF64x2,
  relaxedDotI8x16I7x16S,
  relaxedDotI8x16I7x16AddS,
}

/// One `0xFD`-prefixed SIMD instruction.
class SimdOpInfo {
  const SimdOpInfo({
    required this.name,
    required this.subOpcode,
    required this.kind,
  });

  /// The canonical text name, e.g. `"i32x4.add"`.
  final String name;

  /// The LEB128-encoded sub-opcode value (after `0xFD`).
  final int subOpcode;
  final SimdOpKind kind;

  @override
  bool operator ==(Object other) =>
      other is SimdOpInfo &&
      other.name == name &&
      other.subOpcode == subOpcode &&
      other.kind == kind;

  @override
  int get hashCode => Object.hash(name, subOpcode, kind);
}

/// All SIMD opcodes.
const List<SimdOpInfo> wasmSimdTable = [
  SimdOpInfo(name: 'v128.const', subOpcode: 0x0C, kind: SimdOpKind.v128Const),
  SimdOpInfo(name: 'i8x16.shuffle', subOpcode: 0x0D, kind: SimdOpKind.shuffle),
  SimdOpInfo(
      name: 'i32x4.extract_lane',
      subOpcode: 0x1B,
      kind: SimdOpKind.extractLane),
  SimdOpInfo(name: 'i32x4.splat', subOpcode: 0x11, kind: SimdOpKind.splat),
  SimdOpInfo(name: 'i32x4.eq', subOpcode: 0x37, kind: SimdOpKind.eq),
  SimdOpInfo(name: 'i32x4.ne', subOpcode: 0x38, kind: SimdOpKind.ne),
  SimdOpInfo(name: 'i32x4.lt_s', subOpcode: 0x39, kind: SimdOpKind.ltS),
  SimdOpInfo(name: 'i32x4.lt_u', subOpcode: 0x3A, kind: SimdOpKind.ltU),
  SimdOpInfo(name: 'i32x4.gt_s', subOpcode: 0x3B, kind: SimdOpKind.gtS),
  SimdOpInfo(name: 'i32x4.gt_u', subOpcode: 0x3C, kind: SimdOpKind.gtU),
  SimdOpInfo(name: 'i32x4.le_s', subOpcode: 0x3D, kind: SimdOpKind.leS),
  SimdOpInfo(name: 'i32x4.le_u', subOpcode: 0x3E, kind: SimdOpKind.leU),
  SimdOpInfo(name: 'i32x4.ge_s', subOpcode: 0x3F, kind: SimdOpKind.geS),
  SimdOpInfo(name: 'i32x4.ge_u', subOpcode: 0x40, kind: SimdOpKind.geU),
  SimdOpInfo(name: 'i32x4.abs', subOpcode: 0xA0, kind: SimdOpKind.abs),
  SimdOpInfo(name: 'i32x4.neg', subOpcode: 0xA1, kind: SimdOpKind.neg),
  SimdOpInfo(name: 'i32x4.add', subOpcode: 0xAE, kind: SimdOpKind.add),
  SimdOpInfo(name: 'i32x4.sub', subOpcode: 0xB1, kind: SimdOpKind.sub),
  SimdOpInfo(name: 'i32x4.mul', subOpcode: 0xB5, kind: SimdOpKind.mul),
  SimdOpInfo(name: 'i32x4.min_s', subOpcode: 0xB6, kind: SimdOpKind.minS),
  SimdOpInfo(name: 'i32x4.min_u', subOpcode: 0xB7, kind: SimdOpKind.minU),
  SimdOpInfo(name: 'i32x4.max_s', subOpcode: 0xB8, kind: SimdOpKind.maxS),
  SimdOpInfo(name: 'i32x4.max_u', subOpcode: 0xB9, kind: SimdOpKind.maxU),
  SimdOpInfo(
      name: 'i32x4.extadd_pairwise_i16x8_s',
      subOpcode: 0x7E,
      kind: SimdOpKind.extaddPairwiseI16x8S),
  SimdOpInfo(
      name: 'i32x4.extadd_pairwise_i16x8_u',
      subOpcode: 0x7F,
      kind: SimdOpKind.extaddPairwiseI16x8U),
  SimdOpInfo(
      name: 'i32x4.dot_i16x8_s', subOpcode: 0xBA, kind: SimdOpKind.dotI16x8S),
  SimdOpInfo(
      name: 'i32x4.extmul_low_i16x8_s',
      subOpcode: 0xBC,
      kind: SimdOpKind.extmulLowI16x8S),
  SimdOpInfo(
      name: 'i32x4.extmul_high_i16x8_s',
      subOpcode: 0xBD,
      kind: SimdOpKind.extmulHighI16x8S),
  SimdOpInfo(
      name: 'i32x4.extmul_low_i16x8_u',
      subOpcode: 0xBE,
      kind: SimdOpKind.extmulLowI16x8U),
  SimdOpInfo(
      name: 'i32x4.extmul_high_i16x8_u',
      subOpcode: 0xBF,
      kind: SimdOpKind.extmulHighI16x8U),
  SimdOpInfo(name: 'i8x16.neg', subOpcode: 0x61, kind: SimdOpKind.negI8x16),
  SimdOpInfo(name: 'i8x16.add', subOpcode: 0x6E, kind: SimdOpKind.addI8x16),
  SimdOpInfo(name: 'i8x16.sub', subOpcode: 0x71, kind: SimdOpKind.subI8x16),
  SimdOpInfo(name: 'i16x8.neg', subOpcode: 0x81, kind: SimdOpKind.negI16x8),
  SimdOpInfo(name: 'i16x8.add', subOpcode: 0x8E, kind: SimdOpKind.addI16x8),
  SimdOpInfo(name: 'i16x8.sub', subOpcode: 0x91, kind: SimdOpKind.subI16x8),
  SimdOpInfo(name: 'i16x8.mul', subOpcode: 0x95, kind: SimdOpKind.mulI16x8),
  SimdOpInfo(name: 'i16x8.eq', subOpcode: 0x2D, kind: SimdOpKind.eqI16x8),
  SimdOpInfo(name: 'i16x8.ne', subOpcode: 0x2E, kind: SimdOpKind.neI16x8),
  SimdOpInfo(name: 'i16x8.lt_s', subOpcode: 0x2F, kind: SimdOpKind.ltSI16x8),
  SimdOpInfo(name: 'i16x8.lt_u', subOpcode: 0x30, kind: SimdOpKind.ltUI16x8),
  SimdOpInfo(name: 'i16x8.gt_s', subOpcode: 0x31, kind: SimdOpKind.gtSI16x8),
  SimdOpInfo(name: 'i16x8.gt_u', subOpcode: 0x32, kind: SimdOpKind.gtUI16x8),
  SimdOpInfo(name: 'i16x8.le_s', subOpcode: 0x33, kind: SimdOpKind.leSI16x8),
  SimdOpInfo(name: 'i16x8.le_u', subOpcode: 0x34, kind: SimdOpKind.leUI16x8),
  SimdOpInfo(name: 'i16x8.ge_s', subOpcode: 0x35, kind: SimdOpKind.geSI16x8),
  SimdOpInfo(name: 'i16x8.ge_u', subOpcode: 0x36, kind: SimdOpKind.geUI16x8),
  SimdOpInfo(name: 'i8x16.eq', subOpcode: 0x23, kind: SimdOpKind.eqI8x16),
  SimdOpInfo(name: 'i8x16.ne', subOpcode: 0x24, kind: SimdOpKind.neI8x16),
  SimdOpInfo(name: 'i8x16.lt_s', subOpcode: 0x25, kind: SimdOpKind.ltSI8x16),
  SimdOpInfo(name: 'i8x16.lt_u', subOpcode: 0x26, kind: SimdOpKind.ltUI8x16),
  SimdOpInfo(name: 'i8x16.gt_s', subOpcode: 0x27, kind: SimdOpKind.gtSI8x16),
  SimdOpInfo(name: 'i8x16.gt_u', subOpcode: 0x28, kind: SimdOpKind.gtUI8x16),
  SimdOpInfo(name: 'i8x16.le_s', subOpcode: 0x29, kind: SimdOpKind.leSI8x16),
  SimdOpInfo(name: 'i8x16.le_u', subOpcode: 0x2A, kind: SimdOpKind.leUI8x16),
  SimdOpInfo(name: 'i8x16.ge_s', subOpcode: 0x2B, kind: SimdOpKind.geSI8x16),
  SimdOpInfo(name: 'i8x16.ge_u', subOpcode: 0x2C, kind: SimdOpKind.geUI8x16),
  SimdOpInfo(name: 'i8x16.abs', subOpcode: 0x60, kind: SimdOpKind.absI8x16),
  SimdOpInfo(
      name: 'i8x16.popcnt', subOpcode: 0x62, kind: SimdOpKind.popcntI8x16),
  SimdOpInfo(name: 'i8x16.min_s', subOpcode: 0x76, kind: SimdOpKind.minSI8x16),
  SimdOpInfo(name: 'i8x16.min_u', subOpcode: 0x77, kind: SimdOpKind.minUI8x16),
  SimdOpInfo(name: 'i8x16.max_s', subOpcode: 0x78, kind: SimdOpKind.maxSI8x16),
  SimdOpInfo(name: 'i8x16.max_u', subOpcode: 0x79, kind: SimdOpKind.maxUI8x16),
  SimdOpInfo(
      name: 'i8x16.avgr_u', subOpcode: 0x7B, kind: SimdOpKind.avgrUI8x16),
  SimdOpInfo(name: 'i16x8.abs', subOpcode: 0x80, kind: SimdOpKind.absI16x8),
  SimdOpInfo(name: 'i16x8.min_s', subOpcode: 0x96, kind: SimdOpKind.minSI16x8),
  SimdOpInfo(name: 'i16x8.min_u', subOpcode: 0x97, kind: SimdOpKind.minUI16x8),
  SimdOpInfo(name: 'i16x8.max_s', subOpcode: 0x98, kind: SimdOpKind.maxSI16x8),
  SimdOpInfo(name: 'i16x8.max_u', subOpcode: 0x99, kind: SimdOpKind.maxUI16x8),
  SimdOpInfo(
      name: 'i16x8.avgr_u', subOpcode: 0x9B, kind: SimdOpKind.avgrUI16x8),
  SimdOpInfo(
      name: 'i16x8.extadd_pairwise_i8x16_s',
      subOpcode: 0x7C,
      kind: SimdOpKind.extaddPairwiseI8x16S),
  SimdOpInfo(
      name: 'i16x8.extadd_pairwise_i8x16_u',
      subOpcode: 0x7D,
      kind: SimdOpKind.extaddPairwiseI8x16U),
  SimdOpInfo(
      name: 'i16x8.extmul_low_i8x16_s',
      subOpcode: 0x9C,
      kind: SimdOpKind.extmulLowI8x16S),
  SimdOpInfo(
      name: 'i16x8.extmul_high_i8x16_s',
      subOpcode: 0x9D,
      kind: SimdOpKind.extmulHighI8x16S),
  SimdOpInfo(
      name: 'i16x8.extmul_low_i8x16_u',
      subOpcode: 0x9E,
      kind: SimdOpKind.extmulLowI8x16U),
  SimdOpInfo(
      name: 'i16x8.extmul_high_i8x16_u',
      subOpcode: 0x9F,
      kind: SimdOpKind.extmulHighI8x16U),
  SimdOpInfo(name: 'v128.not', subOpcode: 0x4D, kind: SimdOpKind.not),
  SimdOpInfo(name: 'v128.and', subOpcode: 0x4E, kind: SimdOpKind.and),
  SimdOpInfo(name: 'v128.andnot', subOpcode: 0x4F, kind: SimdOpKind.andNot),
  SimdOpInfo(name: 'v128.or', subOpcode: 0x50, kind: SimdOpKind.or),
  SimdOpInfo(name: 'v128.xor', subOpcode: 0x51, kind: SimdOpKind.xor),
  SimdOpInfo(
      name: 'v128.bitselect', subOpcode: 0x52, kind: SimdOpKind.bitselect),
  SimdOpInfo(name: 'v128.any_true', subOpcode: 0x53, kind: SimdOpKind.anyTrue),
  SimdOpInfo(
      name: 'i8x16.all_true', subOpcode: 0x63, kind: SimdOpKind.allTrueI8x16),
  SimdOpInfo(
      name: 'i8x16.bitmask', subOpcode: 0x64, kind: SimdOpKind.bitmaskI8x16),
  SimdOpInfo(
      name: 'i16x8.all_true', subOpcode: 0x83, kind: SimdOpKind.allTrueI16x8),
  SimdOpInfo(
      name: 'i16x8.bitmask', subOpcode: 0x84, kind: SimdOpKind.bitmaskI16x8),
  SimdOpInfo(
      name: 'i32x4.all_true', subOpcode: 0xA3, kind: SimdOpKind.allTrueI32x4),
  SimdOpInfo(
      name: 'i32x4.bitmask', subOpcode: 0xA4, kind: SimdOpKind.bitmaskI32x4),
  SimdOpInfo(
      name: 'i64x2.all_true', subOpcode: 0xC3, kind: SimdOpKind.allTrueI64x2),
  SimdOpInfo(
      name: 'i64x2.bitmask', subOpcode: 0xC4, kind: SimdOpKind.bitmaskI64x2),
  SimdOpInfo(name: 'i64x2.abs', subOpcode: 0xC0, kind: SimdOpKind.absI64x2),
  SimdOpInfo(name: 'i64x2.neg', subOpcode: 0xC1, kind: SimdOpKind.negI64x2),
  SimdOpInfo(name: 'i64x2.add', subOpcode: 0xCE, kind: SimdOpKind.addI64x2),
  SimdOpInfo(name: 'i64x2.sub', subOpcode: 0xD1, kind: SimdOpKind.subI64x2),
  SimdOpInfo(name: 'i64x2.mul', subOpcode: 0xD5, kind: SimdOpKind.mulI64x2),
  SimdOpInfo(name: 'i64x2.eq', subOpcode: 0xD6, kind: SimdOpKind.eqI64x2),
  SimdOpInfo(name: 'i64x2.ne', subOpcode: 0xD7, kind: SimdOpKind.neI64x2),
  SimdOpInfo(name: 'i64x2.lt_s', subOpcode: 0xD8, kind: SimdOpKind.ltSI64x2),
  SimdOpInfo(name: 'i64x2.gt_s', subOpcode: 0xD9, kind: SimdOpKind.gtSI64x2),
  SimdOpInfo(name: 'i64x2.le_s', subOpcode: 0xDA, kind: SimdOpKind.leSI64x2),
  SimdOpInfo(name: 'i64x2.ge_s', subOpcode: 0xDB, kind: SimdOpKind.geSI64x2),
  SimdOpInfo(name: 'i8x16.shl', subOpcode: 0x6B, kind: SimdOpKind.shlI8x16),
  SimdOpInfo(name: 'i8x16.shr_s', subOpcode: 0x6C, kind: SimdOpKind.shrSI8x16),
  SimdOpInfo(name: 'i8x16.shr_u', subOpcode: 0x6D, kind: SimdOpKind.shrUI8x16),
  SimdOpInfo(name: 'i16x8.shl', subOpcode: 0x8B, kind: SimdOpKind.shlI16x8),
  SimdOpInfo(name: 'i16x8.shr_s', subOpcode: 0x8C, kind: SimdOpKind.shrSI16x8),
  SimdOpInfo(name: 'i16x8.shr_u', subOpcode: 0x8D, kind: SimdOpKind.shrUI16x8),
  SimdOpInfo(name: 'i32x4.shl', subOpcode: 0xAB, kind: SimdOpKind.shlI32x4),
  SimdOpInfo(name: 'i32x4.shr_s', subOpcode: 0xAC, kind: SimdOpKind.shrSI32x4),
  SimdOpInfo(name: 'i32x4.shr_u', subOpcode: 0xAD, kind: SimdOpKind.shrUI32x4),
  SimdOpInfo(name: 'i64x2.shl', subOpcode: 0xCB, kind: SimdOpKind.shlI64x2),
  SimdOpInfo(name: 'i64x2.shr_s', subOpcode: 0xCC, kind: SimdOpKind.shrSI64x2),
  SimdOpInfo(name: 'i64x2.shr_u', subOpcode: 0xCD, kind: SimdOpKind.shrUI64x2),
  SimdOpInfo(name: 'v128.load', subOpcode: 0x00, kind: SimdOpKind.load),
  SimdOpInfo(name: 'v128.store', subOpcode: 0x0B, kind: SimdOpKind.store),
  SimdOpInfo(name: 'i8x16.splat', subOpcode: 0x0F, kind: SimdOpKind.splatI8x16),
  SimdOpInfo(name: 'i16x8.splat', subOpcode: 0x10, kind: SimdOpKind.splatI16x8),
  SimdOpInfo(name: 'i64x2.splat', subOpcode: 0x12, kind: SimdOpKind.splatI64x2),
  SimdOpInfo(name: 'f32x4.splat', subOpcode: 0x13, kind: SimdOpKind.splatF32x4),
  SimdOpInfo(name: 'f64x2.splat', subOpcode: 0x14, kind: SimdOpKind.splatF64x2),
  SimdOpInfo(name: 'i8x16.swizzle', subOpcode: 0x0E, kind: SimdOpKind.swizzle),
  SimdOpInfo(
      name: 'i8x16.extract_lane_s',
      subOpcode: 0x15,
      kind: SimdOpKind.extractLaneI8x16S),
  SimdOpInfo(
      name: 'i8x16.extract_lane_u',
      subOpcode: 0x16,
      kind: SimdOpKind.extractLaneI8x16U),
  SimdOpInfo(
      name: 'i8x16.replace_lane',
      subOpcode: 0x17,
      kind: SimdOpKind.replaceLaneI8x16),
  SimdOpInfo(
      name: 'i16x8.extract_lane_s',
      subOpcode: 0x18,
      kind: SimdOpKind.extractLaneI16x8S),
  SimdOpInfo(
      name: 'i16x8.extract_lane_u',
      subOpcode: 0x19,
      kind: SimdOpKind.extractLaneI16x8U),
  SimdOpInfo(
      name: 'i16x8.replace_lane',
      subOpcode: 0x1A,
      kind: SimdOpKind.replaceLaneI16x8),
  SimdOpInfo(
      name: 'i32x4.replace_lane',
      subOpcode: 0x1C,
      kind: SimdOpKind.replaceLaneI32x4),
  SimdOpInfo(
      name: 'i64x2.extract_lane',
      subOpcode: 0x1D,
      kind: SimdOpKind.extractLaneI64x2),
  SimdOpInfo(
      name: 'i64x2.replace_lane',
      subOpcode: 0x1E,
      kind: SimdOpKind.replaceLaneI64x2),
  SimdOpInfo(
      name: 'f32x4.extract_lane',
      subOpcode: 0x1F,
      kind: SimdOpKind.extractLaneF32x4),
  SimdOpInfo(
      name: 'f32x4.replace_lane',
      subOpcode: 0x20,
      kind: SimdOpKind.replaceLaneF32x4),
  SimdOpInfo(
      name: 'f64x2.extract_lane',
      subOpcode: 0x21,
      kind: SimdOpKind.extractLaneF64x2),
  SimdOpInfo(
      name: 'f64x2.replace_lane',
      subOpcode: 0x22,
      kind: SimdOpKind.replaceLaneF64x2),
  SimdOpInfo(name: 'f32x4.abs', subOpcode: 0xE0, kind: SimdOpKind.absF32x4),
  SimdOpInfo(name: 'f32x4.mul', subOpcode: 0xE6, kind: SimdOpKind.mulF32x4),
  SimdOpInfo(name: 'f32x4.min', subOpcode: 0xE8, kind: SimdOpKind.minF32x4),
  SimdOpInfo(name: 'f32x4.neg', subOpcode: 0xE1, kind: SimdOpKind.negF32x4),
  SimdOpInfo(name: 'f32x4.sqrt', subOpcode: 0xE3, kind: SimdOpKind.sqrtF32x4),
  SimdOpInfo(name: 'f32x4.add', subOpcode: 0xE4, kind: SimdOpKind.addF32x4),
  SimdOpInfo(name: 'f32x4.sub', subOpcode: 0xE5, kind: SimdOpKind.subF32x4),
  SimdOpInfo(name: 'f32x4.div', subOpcode: 0xE7, kind: SimdOpKind.divF32x4),
  SimdOpInfo(name: 'f32x4.eq', subOpcode: 0x41, kind: SimdOpKind.eqF32x4),
  SimdOpInfo(name: 'f32x4.ne', subOpcode: 0x42, kind: SimdOpKind.neF32x4),
  SimdOpInfo(name: 'f32x4.lt', subOpcode: 0x43, kind: SimdOpKind.ltF32x4),
  SimdOpInfo(name: 'f32x4.gt', subOpcode: 0x44, kind: SimdOpKind.gtF32x4),
  SimdOpInfo(name: 'f32x4.le', subOpcode: 0x45, kind: SimdOpKind.leF32x4),
  SimdOpInfo(name: 'f32x4.ge', subOpcode: 0x46, kind: SimdOpKind.geF32x4),
  SimdOpInfo(
      name: 'i32x4.trunc_sat_f32x4_s',
      subOpcode: 0xF8,
      kind: SimdOpKind.truncSatF32x4S),
  SimdOpInfo(
      name: 'i32x4.trunc_sat_f32x4_u',
      subOpcode: 0xF9,
      kind: SimdOpKind.truncSatF32x4U),
  SimdOpInfo(
      name: 'f32x4.convert_i32x4_s',
      subOpcode: 0xFA,
      kind: SimdOpKind.convertI32x4S),
  SimdOpInfo(
      name: 'f32x4.convert_i32x4_u',
      subOpcode: 0xFB,
      kind: SimdOpKind.convertI32x4U),
  SimdOpInfo(
      name: 'i64x2.extmul_low_i32x4_s',
      subOpcode: 0xDC,
      kind: SimdOpKind.extmulLowI64x2S),
  SimdOpInfo(
      name: 'i64x2.extmul_high_i32x4_s',
      subOpcode: 0xDD,
      kind: SimdOpKind.extmulHighI64x2S),
  SimdOpInfo(
      name: 'i64x2.extmul_low_i32x4_u',
      subOpcode: 0xDE,
      kind: SimdOpKind.extmulLowI64x2U),
  SimdOpInfo(
      name: 'i64x2.extmul_high_i32x4_u',
      subOpcode: 0xDF,
      kind: SimdOpKind.extmulHighI64x2U),
  SimdOpInfo(
      name: 'i16x8.q15mulr_sat_s',
      subOpcode: 0x82,
      kind: SimdOpKind.q15mulrSatI16x8S),
  SimdOpInfo(
      name: 'i32x4.trunc_sat_f64x2_s_zero',
      subOpcode: 0xFC,
      kind: SimdOpKind.truncSatF64x2SZero),
  SimdOpInfo(
      name: 'i32x4.trunc_sat_f64x2_u_zero',
      subOpcode: 0xFD,
      kind: SimdOpKind.truncSatF64x2UZero),
  SimdOpInfo(
      name: 'i16x8.extend_low_i8x16_s',
      subOpcode: 0x87,
      kind: SimdOpKind.extendLowI8x16S),
  SimdOpInfo(
      name: 'i16x8.extend_high_i8x16_s',
      subOpcode: 0x88,
      kind: SimdOpKind.extendHighI8x16S),
  SimdOpInfo(
      name: 'i16x8.extend_low_i8x16_u',
      subOpcode: 0x89,
      kind: SimdOpKind.extendLowI8x16U),
  SimdOpInfo(
      name: 'i16x8.extend_high_i8x16_u',
      subOpcode: 0x8A,
      kind: SimdOpKind.extendHighI8x16U),
  SimdOpInfo(
      name: 'i32x4.extend_low_i16x8_s',
      subOpcode: 0xA7,
      kind: SimdOpKind.extendLowI16x8S),
  SimdOpInfo(
      name: 'i32x4.extend_high_i16x8_s',
      subOpcode: 0xA8,
      kind: SimdOpKind.extendHighI16x8S),
  SimdOpInfo(
      name: 'i32x4.extend_low_i16x8_u',
      subOpcode: 0xA9,
      kind: SimdOpKind.extendLowI16x8U),
  SimdOpInfo(
      name: 'i32x4.extend_high_i16x8_u',
      subOpcode: 0xAA,
      kind: SimdOpKind.extendHighI16x8U),
  SimdOpInfo(
      name: 'i64x2.extend_low_i32x4_s',
      subOpcode: 0xC7,
      kind: SimdOpKind.extendLowI32x4S),
  SimdOpInfo(
      name: 'i64x2.extend_high_i32x4_s',
      subOpcode: 0xC8,
      kind: SimdOpKind.extendHighI32x4S),
  SimdOpInfo(
      name: 'i64x2.extend_low_i32x4_u',
      subOpcode: 0xC9,
      kind: SimdOpKind.extendLowI32x4U),
  SimdOpInfo(
      name: 'i64x2.extend_high_i32x4_u',
      subOpcode: 0xCA,
      kind: SimdOpKind.extendHighI32x4U),
  SimdOpInfo(
      name: 'i8x16.narrow_i16x8_s',
      subOpcode: 0x65,
      kind: SimdOpKind.narrowI16x8S),
  SimdOpInfo(
      name: 'i8x16.narrow_i16x8_u',
      subOpcode: 0x66,
      kind: SimdOpKind.narrowI16x8U),
  SimdOpInfo(
      name: 'i16x8.narrow_i32x4_s',
      subOpcode: 0x85,
      kind: SimdOpKind.narrowI32x4S),
  SimdOpInfo(
      name: 'i16x8.narrow_i32x4_u',
      subOpcode: 0x86,
      kind: SimdOpKind.narrowI32x4U),
  SimdOpInfo(
      name: 'f32x4.demote_f64x2_zero',
      subOpcode: 0x5E,
      kind: SimdOpKind.demoteF64x2Zero),
  SimdOpInfo(
      name: 'f64x2.promote_low_f32x4',
      subOpcode: 0x5F,
      kind: SimdOpKind.promoteLowF32x4),
  SimdOpInfo(
      name: 'f64x2.convert_low_i32x4_s',
      subOpcode: 0xFE,
      kind: SimdOpKind.convertLowI32x4S),
  SimdOpInfo(
      name: 'f64x2.convert_low_i32x4_u',
      subOpcode: 0xFF,
      kind: SimdOpKind.convertLowI32x4U),
  SimdOpInfo(name: 'f64x2.neg', subOpcode: 0xED, kind: SimdOpKind.negF64x2),
  SimdOpInfo(name: 'f64x2.sqrt', subOpcode: 0xEF, kind: SimdOpKind.sqrtF64x2),
  SimdOpInfo(name: 'f64x2.add', subOpcode: 0xF0, kind: SimdOpKind.addF64x2),
  SimdOpInfo(name: 'f64x2.sub', subOpcode: 0xF1, kind: SimdOpKind.subF64x2),
  SimdOpInfo(name: 'f64x2.mul', subOpcode: 0xF2, kind: SimdOpKind.mulF64x2),
  SimdOpInfo(name: 'f64x2.div', subOpcode: 0xF3, kind: SimdOpKind.divF64x2),
  SimdOpInfo(name: 'f64x2.eq', subOpcode: 0x47, kind: SimdOpKind.eqF64x2),
  SimdOpInfo(name: 'f64x2.ne', subOpcode: 0x48, kind: SimdOpKind.neF64x2),
  SimdOpInfo(name: 'f64x2.lt', subOpcode: 0x49, kind: SimdOpKind.ltF64x2),
  SimdOpInfo(name: 'f64x2.gt', subOpcode: 0x4A, kind: SimdOpKind.gtF64x2),
  SimdOpInfo(name: 'f64x2.le', subOpcode: 0x4B, kind: SimdOpKind.leF64x2),
  SimdOpInfo(name: 'f64x2.ge', subOpcode: 0x4C, kind: SimdOpKind.geF64x2),
  SimdOpInfo(
      name: 'i8x16.add_sat_s', subOpcode: 0x6F, kind: SimdOpKind.addSatI8x16S),
  SimdOpInfo(
      name: 'i8x16.add_sat_u', subOpcode: 0x70, kind: SimdOpKind.addSatI8x16U),
  SimdOpInfo(
      name: 'i8x16.sub_sat_s', subOpcode: 0x72, kind: SimdOpKind.subSatI8x16S),
  SimdOpInfo(
      name: 'i8x16.sub_sat_u', subOpcode: 0x73, kind: SimdOpKind.subSatI8x16U),
  SimdOpInfo(
      name: 'i16x8.add_sat_s', subOpcode: 0x8F, kind: SimdOpKind.addSatI16x8S),
  SimdOpInfo(
      name: 'i16x8.add_sat_u', subOpcode: 0x90, kind: SimdOpKind.addSatI16x8U),
  SimdOpInfo(
      name: 'i16x8.sub_sat_s', subOpcode: 0x92, kind: SimdOpKind.subSatI16x8S),
  SimdOpInfo(
      name: 'i16x8.sub_sat_u', subOpcode: 0x93, kind: SimdOpKind.subSatI16x8U),
  SimdOpInfo(name: 'f32x4.max', subOpcode: 0xE9, kind: SimdOpKind.maxF32x4),
  SimdOpInfo(name: 'f32x4.pmin', subOpcode: 0xEA, kind: SimdOpKind.pminF32x4),
  SimdOpInfo(name: 'f32x4.pmax', subOpcode: 0xEB, kind: SimdOpKind.pmaxF32x4),
  SimdOpInfo(name: 'f64x2.abs', subOpcode: 0xEC, kind: SimdOpKind.absF64x2),
  SimdOpInfo(name: 'f64x2.min', subOpcode: 0xF4, kind: SimdOpKind.minF64x2),
  SimdOpInfo(name: 'f64x2.max', subOpcode: 0xF5, kind: SimdOpKind.maxF64x2),
  SimdOpInfo(name: 'f64x2.pmin', subOpcode: 0xF6, kind: SimdOpKind.pminF64x2),
  SimdOpInfo(name: 'f64x2.pmax', subOpcode: 0xF7, kind: SimdOpKind.pmaxF64x2),
  SimdOpInfo(name: 'f32x4.ceil', subOpcode: 0x67, kind: SimdOpKind.ceilF32x4),
  SimdOpInfo(name: 'f32x4.floor', subOpcode: 0x68, kind: SimdOpKind.floorF32x4),
  SimdOpInfo(name: 'f32x4.trunc', subOpcode: 0x69, kind: SimdOpKind.truncF32x4),
  SimdOpInfo(
      name: 'f32x4.nearest', subOpcode: 0x6A, kind: SimdOpKind.nearestF32x4),
  SimdOpInfo(name: 'f64x2.ceil', subOpcode: 0x74, kind: SimdOpKind.ceilF64x2),
  SimdOpInfo(name: 'f64x2.floor', subOpcode: 0x75, kind: SimdOpKind.floorF64x2),
  SimdOpInfo(name: 'f64x2.trunc', subOpcode: 0x7A, kind: SimdOpKind.truncF64x2),
  SimdOpInfo(
      name: 'f64x2.nearest', subOpcode: 0x94, kind: SimdOpKind.nearestF64x2),
  SimdOpInfo(
      name: 'v128.load8_splat', subOpcode: 0x07, kind: SimdOpKind.load8Splat),
  SimdOpInfo(
      name: 'v128.load16_splat', subOpcode: 0x08, kind: SimdOpKind.load16Splat),
  SimdOpInfo(
      name: 'v128.load32_splat', subOpcode: 0x09, kind: SimdOpKind.load32Splat),
  SimdOpInfo(
      name: 'v128.load64_splat', subOpcode: 0x0A, kind: SimdOpKind.load64Splat),
  SimdOpInfo(
      name: 'v128.load32_zero', subOpcode: 0x5C, kind: SimdOpKind.load32Zero),
  SimdOpInfo(
      name: 'v128.load64_zero', subOpcode: 0x5D, kind: SimdOpKind.load64Zero),
  SimdOpInfo(
      name: 'v128.load8x8_s', subOpcode: 0x01, kind: SimdOpKind.load8x8S),
  SimdOpInfo(
      name: 'v128.load8x8_u', subOpcode: 0x02, kind: SimdOpKind.load8x8U),
  SimdOpInfo(
      name: 'v128.load16x4_s', subOpcode: 0x03, kind: SimdOpKind.load16x4S),
  SimdOpInfo(
      name: 'v128.load16x4_u', subOpcode: 0x04, kind: SimdOpKind.load16x4U),
  SimdOpInfo(
      name: 'v128.load32x2_s', subOpcode: 0x05, kind: SimdOpKind.load32x2S),
  SimdOpInfo(
      name: 'v128.load32x2_u', subOpcode: 0x06, kind: SimdOpKind.load32x2U),
  SimdOpInfo(
      name: 'v128.load8_lane', subOpcode: 0x54, kind: SimdOpKind.load8Lane),
  SimdOpInfo(
      name: 'v128.store8_lane', subOpcode: 0x58, kind: SimdOpKind.store8Lane),
  SimdOpInfo(
      name: 'v128.load16_lane', subOpcode: 0x55, kind: SimdOpKind.load16Lane),
  SimdOpInfo(
      name: 'v128.store16_lane', subOpcode: 0x59, kind: SimdOpKind.store16Lane),
  SimdOpInfo(
      name: 'v128.load32_lane', subOpcode: 0x56, kind: SimdOpKind.load32Lane),
  SimdOpInfo(
      name: 'v128.store32_lane', subOpcode: 0x5A, kind: SimdOpKind.store32Lane),
  SimdOpInfo(
      name: 'v128.load64_lane', subOpcode: 0x57, kind: SimdOpKind.load64Lane),
  SimdOpInfo(
      name: 'v128.store64_lane', subOpcode: 0x5B, kind: SimdOpKind.store64Lane),
  SimdOpInfo(
      name: 'i8x16.relaxed_swizzle',
      subOpcode: 0x100,
      kind: SimdOpKind.relaxedSwizzle),
  SimdOpInfo(
      name: 'i16x8.relaxed_q15mulr_s',
      subOpcode: 0x111,
      kind: SimdOpKind.relaxedQ15mulrI16x8S),
  SimdOpInfo(
      name: 'f32x4.relaxed_min',
      subOpcode: 0x10d,
      kind: SimdOpKind.relaxedMinF32x4),
  SimdOpInfo(
      name: 'f32x4.relaxed_max',
      subOpcode: 0x10e,
      kind: SimdOpKind.relaxedMaxF32x4),
  SimdOpInfo(
      name: 'f64x2.relaxed_min',
      subOpcode: 0x10f,
      kind: SimdOpKind.relaxedMinF64x2),
  SimdOpInfo(
      name: 'f64x2.relaxed_max',
      subOpcode: 0x110,
      kind: SimdOpKind.relaxedMaxF64x2),
  SimdOpInfo(
      name: 'i8x16.relaxed_laneselect',
      subOpcode: 0x109,
      kind: SimdOpKind.relaxedLaneselectI8x16),
  SimdOpInfo(
      name: 'i16x8.relaxed_laneselect',
      subOpcode: 0x10a,
      kind: SimdOpKind.relaxedLaneselectI16x8),
  SimdOpInfo(
      name: 'i32x4.relaxed_laneselect',
      subOpcode: 0x10b,
      kind: SimdOpKind.relaxedLaneselectI32x4),
  SimdOpInfo(
      name: 'i64x2.relaxed_laneselect',
      subOpcode: 0x10c,
      kind: SimdOpKind.relaxedLaneselectI64x2),
  SimdOpInfo(
      name: 'f32x4.relaxed_madd',
      subOpcode: 0x105,
      kind: SimdOpKind.relaxedMaddF32x4),
  SimdOpInfo(
      name: 'f32x4.relaxed_nmadd',
      subOpcode: 0x106,
      kind: SimdOpKind.relaxedNmaddF32x4),
  SimdOpInfo(
      name: 'f64x2.relaxed_madd',
      subOpcode: 0x107,
      kind: SimdOpKind.relaxedMaddF64x2),
  SimdOpInfo(
      name: 'f64x2.relaxed_nmadd',
      subOpcode: 0x108,
      kind: SimdOpKind.relaxedNmaddF64x2),
  SimdOpInfo(
      name: 'i16x8.relaxed_dot_i8x16_i7x16_s',
      subOpcode: 0x112,
      kind: SimdOpKind.relaxedDotI8x16I7x16S),
  SimdOpInfo(
      name: 'i32x4.relaxed_dot_i8x16_i7x16_add_s',
      subOpcode: 0x113,
      kind: SimdOpKind.relaxedDotI8x16I7x16AddS),
];

/// SIMD lookup by sub-opcode value.
final Map<int, SimdOpInfo> wasmSimdByCode = Map<int, SimdOpInfo>.unmodifiable({
  for (final op in wasmSimdTable) op.subOpcode: op,
});

/// SIMD lookup by canonical text name.
final Map<String, SimdOpInfo> wasmSimdByName =
    Map<String, SimdOpInfo>.unmodifiable({
  for (final op in wasmSimdTable) op.name: op,
});

/// Look up a SIMD op by sub-opcode value.
SimdOpInfo? getSimdOp(int subOpcode) => wasmSimdByCode[subOpcode];

/// Look up a SIMD op by canonical text name.
SimdOpInfo? getSimdOpByName(String name) => wasmSimdByName[name];
