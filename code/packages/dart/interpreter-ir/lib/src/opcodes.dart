/// Opcode category helpers and type-string constants.
///
/// The Dart lane of the reference `opcodes` module.
library;

import 'op_registry.dart' as registry;

// ---------------------------------------------------------------------------
// Type-string constants
// ---------------------------------------------------------------------------

/// The dynamic (unknown) type used by untyped languages before profiling.
const String dynamicType = 'any';

/// Sentinel written by the profiler when a slot has seen multiple types.
const String polymorphicType = 'polymorphic';

/// The type hint produced by `alloc_closure` instructions.
const String closureType = 'closure';

/// The type hint produced by `landingpad` instructions.
const String exceptionType = 'exception';

/// The concrete types recognised by every LANG-pipeline backend.
const List<String> concreteTypes = [
  'u8',
  'u16',
  'u32',
  'u64',
  'i8',
  'i16',
  'i32',
  'i64',
  'f32',
  'f64',
  'bool',
  strType,
];

/// The representation-agnostic string type hint.
const String strType = 'str';

/// Return `true` if [typeHint] is the shared string scalar type.
bool isStrType(String typeHint) => typeHint == strType;

// ---------------------------------------------------------------------------
// Reference-type helpers
// ---------------------------------------------------------------------------

/// Return `true` if [typeHint] is a heap-reference type `"ref<T>"`.
bool isRefType(String typeHint) =>
    typeHint.startsWith('ref<') && typeHint.endsWith('>');

/// Return the inner `T` for `"ref<T>"`, or null for non-reference types.
String? unwrapRefType(String typeHint) {
  if (!isRefType(typeHint)) {
    return null;
  }
  return typeHint.substring('ref<'.length, typeHint.length - '>'.length);
}

/// Wrap [inner] as a reference type string.
String makeRefType(String inner) => 'ref<$inner>';

// ---------------------------------------------------------------------------
// Array-type helpers
// ---------------------------------------------------------------------------

/// Return `true` if [typeHint] is an array type `"array<T>"`.
bool isArrayType(String typeHint) =>
    typeHint.startsWith('array<') && typeHint.endsWith('>');

/// Return the element `T` for `"array<T>"`, or null.
String? arrayElemType(String typeHint) {
  if (!isArrayType(typeHint)) {
    return null;
  }
  return typeHint.substring('array<'.length, typeHint.length - '>'.length);
}

/// Wrap [elem] as an array type string.
String makeArrayType(String elem) => 'array<$elem>';

/// The four array opcodes.
bool isArrayOp(String op) =>
    const {'alloc_array', 'array_len', 'array_get', 'array_set'}.contains(op);

// ---------------------------------------------------------------------------
// String opcode helpers
// ---------------------------------------------------------------------------

/// Return `true` if [op] is one of the string opcodes.
bool isStringOp(String op) => const {
      'str_const',
      'str_len',
      'str_index',
      'str_concat',
      'str_slice',
      'str_eq',
      'str_cmp',
      'print_str',
    }.contains(op);

// ---------------------------------------------------------------------------
// Opcode category predicates
// ---------------------------------------------------------------------------

/// Integer and floating-point arithmetic.
bool isArithmetic(String op) =>
    const {'add', 'sub', 'mul', 'div', 'mod', 'neg'}.contains(op);

/// Bitwise operations.
bool isBitwise(String op) =>
    const {'and', 'or', 'xor', 'not', 'shl', 'shr'}.contains(op);

/// Comparison operations — all produce a `bool`.
bool isCmp(String op) => const {
      'cmp_eq',
      'cmp_ne',
      'cmp_lt',
      'cmp_le',
      'cmp_gt',
      'cmp_ge',
    }.contains(op);

/// Conditional and unconditional branches.
bool isBranch(String op) =>
    const {'jmp', 'jmp_if_true', 'jmp_if_false'}.contains(op);

/// Control-flow terminators (labels count here because they delimit blocks).
bool isControl(String op) => const {'label', 'ret', 'ret_void'}.contains(op);

/// Register and memory loads/stores.
bool isMemory(String op) =>
    const {'load_reg', 'store_reg', 'load_mem', 'store_mem'}.contains(op);

/// Module-level global variable operations.
bool isGlobal(String op) => const {'global_load', 'global_store'}.contains(op);

/// Function calls.
bool isCall(String op) => const {'call', 'call_builtin'}.contains(op);

/// I/O operations.
bool isIo(String op) => const {'io_in', 'io_out'}.contains(op);

/// Closure allocation and application opcodes.
bool isClosureOp(String op) =>
    const {'alloc_closure', 'call_closure'}.contains(op);

/// Type coercions and assertions.
bool isCoercion(String op) => const {'cast', 'type_assert'}.contains(op);

/// Return `true` if [op] is one of the three exception opcodes.
bool isExceptionOp(String op) =>
    const {'throw', 'catch', 'landingpad'}.contains(op);

/// Return `true` if [op] is the `trap` terminator.
bool isTrapOp(String op) => op == 'trap';

/// Return `true` if control never falls through [op] to the next instruction.
bool isTerminator(String op) =>
    const {'jmp', 'ret', 'ret_void', 'throw'}.contains(op) || isTrapOp(op);

/// The trap kinds [op] may raise. Empty for an op that never traps.
List<String> trapKinds(String op) {
  if (op == 'array_get' || op == 'array_set') {
    return const ['Trap.Bounds'];
  }
  if (op == 'unbox') {
    return const ['Trap.Null'];
  }
  final spec = registry.lookup(op);
  if (spec != null && spec.kind == registry.OpKind.op) {
    return spec.mayTrap;
  }
  return const [];
}

/// Return `true` if executing [op] could end the program with a trap.
bool mayTrap(String op) => trapKinds(op).isNotEmpty;

/// Numeric conversions between `integer` and `real`.
bool isConversion(String op) => const {
      'int_to_real',
      'real_to_int_trunc',
      'real_to_int_floor',
    }.contains(op);

/// Heap / GC operations.
bool isHeap(String op) => const {
      'alloc',
      'box',
      'unbox',
      'field_load',
      'field_store',
      'is_null',
      'safepoint',
    }.contains(op);

/// Return `true` if [op] produces a result value (has a non-null dest).
bool isValueProducing(String op) {
  if (isArithmetic(op) || isBitwise(op) || isCmp(op)) {
    return true;
  }
  if (const {
    'const',
    'load_reg',
    'load_mem',
    'call',
    'call_builtin',
    'io_in',
    'cast',
    'alloc',
    'box',
    'unbox',
    'field_load',
    'is_null',
    'alloc_array',
    'array_len',
    'array_get',
    'str_const',
    'str_len',
    'str_index',
    'str_concat',
    'str_slice',
    'str_eq',
    'str_cmp',
    'global_load',
    'int_to_real',
    'real_to_int_trunc',
    'real_to_int_floor',
    'alloc_closure',
    'call_closure',
    'landingpad',
    'task_spawn',
    'task_current',
    'task_join',
    'task_check_cancel',
    'group_new',
    'group_spawn',
    'chan_new',
    'chan_recv',
    'chan_try_send',
    'chan_try_recv',
    'select_new',
    'select_recv',
    'select_send',
    'select_join',
    'select_timer',
    'select_cancel',
    'select_wait',
    'select_default',
  }.contains(op)) {
    return true;
  }
  final spec = registry.lookup(op);
  return spec != null && spec.kind == registry.OpKind.op && spec.dest;
}

/// Return `true` if [op] has side effects beyond producing a value.
bool hasSideEffects(String op) {
  if (isBranch(op) || isControl(op)) {
    return true;
  }
  return const {
    'store_reg',
    'store_mem',
    'io_out',
    'type_assert',
    'field_store',
    'safepoint',
    'print_str',
    'global_store',
    'throw',
    'catch',
    'landingpad',
    'task_yield',
    'task_sleep',
    'task_cancel',
    'task_detach',
    'group_join',
    'group_cancel',
    'group_close',
    'chan_send',
    'chan_close',
    'trap',
    'i64_div_floor',
    'i64_mod_floor',
    'i64_add_ovf',
    'i64_sub_ovf',
    'i64_mul_ovf',
    'i64_neg_ovf',
    'str_index',
    'str_slice',
    'str_concat',
  }.contains(op);
}

/// Return `true` if [op] may trigger a GC cycle.
bool isAllocating(String op) => const {
      'alloc',
      'box',
      'safepoint',
      'str_concat',
      'str_slice',
      'alloc_array',
      'alloc_closure',
      'task_spawn',
      'group_new',
      'group_spawn',
      'chan_new',
      'select_new',
    }.contains(op);

// ---------------------------------------------------------------------------
// Concurrency opcodes
// ---------------------------------------------------------------------------

/// Return `true` if [op] is a **task** opcode.
bool isTask(String op) => const {
      'task_spawn',
      'task_current',
      'task_yield',
      'task_sleep',
      'task_join',
      'task_cancel',
      'task_check_cancel',
      'task_detach',
    }.contains(op);

/// Return `true` if [op] is a **task-group** opcode.
bool isTaskGroup(String op) => const {
      'group_new',
      'group_spawn',
      'group_join',
      'group_cancel',
      'group_close',
    }.contains(op);

/// Return `true` if [op] is a **channel** opcode.
bool isChannel(String op) => const {
      'chan_new',
      'chan_send',
      'chan_recv',
      'chan_try_send',
      'chan_try_recv',
      'chan_close',
    }.contains(op);

/// Return `true` if [op] is a **select** opcode.
bool isSelect(String op) => const {
      'select_new',
      'select_recv',
      'select_send',
      'select_join',
      'select_timer',
      'select_cancel',
      'select_wait',
      'select_default',
    }.contains(op);

/// Return `true` if [op] is ANY concurrency opcode.
bool isConcurrency(String op) =>
    isTask(op) || isTaskGroup(op) || isChannel(op) || isSelect(op);

/// Return `true` if [op] may **park** the current task.
bool isParking(String op) => const {
      'task_yield',
      'task_sleep',
      'task_join',
      'chan_send',
      'chan_recv',
      'group_join',
      'select_wait',
    }.contains(op);

// ---------------------------------------------------------------------------
// Concurrency type-string helpers
// ---------------------------------------------------------------------------

/// Return `true` if [typeHint] is a task type `"task<T>"`.
bool isTaskType(String typeHint) =>
    typeHint.startsWith('task<') && typeHint.endsWith('>');

/// Return `true` if [typeHint] is a channel type `"channel<T>"`.
bool isChannelType(String typeHint) =>
    typeHint.startsWith('channel<') && typeHint.endsWith('>');

/// Return `true` if [typeHint] is an option type `"option<T>"`.
bool isOptionType(String typeHint) =>
    typeHint.startsWith('option<') && typeHint.endsWith('>');

/// Return `true` if [typeHint] is any concurrency-specific type.
bool isConcurrencyType(String typeHint) =>
    isTaskType(typeHint) ||
    isChannelType(typeHint) ||
    isOptionType(typeHint) ||
    const {'task_group', 'select_set', 'cancel_token', 'deadline'}
        .contains(typeHint);

/// Construct a `"task<T>"` type string.
String makeTaskType(String inner) => 'task<$inner>';

/// Extract the element type from a `"task<T>"` string.
String? unwrapTaskType(String typeHint) {
  if (!isTaskType(typeHint)) {
    return null;
  }
  return typeHint.substring('task<'.length, typeHint.length - 1);
}

/// Construct a `"channel<T>"` type string.
String makeChannelType(String inner) => 'channel<$inner>';

/// Extract the element type from a `"channel<T>"` string.
String? unwrapChannelType(String typeHint) {
  if (!isChannelType(typeHint)) {
    return null;
  }
  return typeHint.substring('channel<'.length, typeHint.length - 1);
}

/// Construct an `"option<T>"` type string.
String makeOptionType(String inner) => 'option<$inner>';

/// Extract the element type from an `"option<T>"` string.
String? unwrapOptionType(String typeHint) {
  if (!isOptionType(typeHint)) {
    return null;
  }
  return typeHint.substring('option<'.length, typeHint.length - 1);
}

/// Return `true` if [op] is a recognised IIR mnemonic.
bool isKnownOp(String op) =>
    op == 'const' ||
    isArithmetic(op) ||
    isBitwise(op) ||
    isCmp(op) ||
    isBranch(op) ||
    isControl(op) ||
    isMemory(op) ||
    isCall(op) ||
    isIo(op) ||
    isCoercion(op) ||
    isHeap(op) ||
    isGlobal(op) ||
    isArrayOp(op) ||
    isConversion(op) ||
    isStringOp(op) ||
    isClosureOp(op) ||
    isConcurrency(op) ||
    isExceptionOp(op) ||
    registry.isStandardOpMnemonic(op);

/// Return `true` if [typeHint] is a concrete (non-dynamic) type.
bool isConcreteType(String typeHint) =>
    concreteTypes.contains(typeHint) || isRefType(typeHint);
