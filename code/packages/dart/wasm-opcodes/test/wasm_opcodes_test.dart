/// Mirror of the reference `wasm-opcodes` test module.
library;

import 'package:coding_adventures_wasm_opcodes/wasm_opcodes.dart';
import 'package:coding_adventures_wasm_types/wasm_types.dart';
import 'package:test/test.dart';

void main() {
  test('looks up known opcode metadata', () {
    final opcode = opcodeByCode(0x6c);
    expect(opcode?.mnemonic, 'i32.mul');
  });

  test('info value equality and hashing', () {
    const a = OpcodeInfo(
        name: 'i32.add',
        opcode: 0x6a,
        category: 'numeric_i32',
        immediates: [],
        stackPop: 2,
        stackPush: 1);
    expect(a, getOpcodeByName('i32.add'));
    expect(a.hashCode, getOpcodeByName('i32.add').hashCode);
    expect(a == getOpcodeByName('i32.sub')!, isFalse);
    expect(
        a ==
            const OpcodeInfo(
                name: 'i32.add',
                opcode: 0x6a,
                category: 'numeric_i32',
                immediates: ['x'],
                stackPop: 2,
                stackPush: 1),
        isFalse);
    expect(
        a ==
            const OpcodeInfo(
                name: 'i32.add',
                opcode: 0x6a,
                category: 'other',
                immediates: [],
                stackPop: 2,
                stackPush: 1),
        isFalse);
    expect(a == 'not an opcode', isFalse);
    expect(a.mnemonic, 'i32.add');

    const at = AtomicOpInfo(
        name: 'i32.atomic.load',
        subOpcode: 0x10,
        kind: AtomicOpKind.load,
        valueType: ValueType.i32,
        naturalAlign: 4);
    expect(at, getAtomicOp(0x10));
    expect(at.hashCode, getAtomicOp(0x10).hashCode);
    expect(at == getAtomicOp(0x11)!, isFalse);
    expect(at == 'not an op', isFalse);

    const s = SimdOpInfo(
        name: 'i32x4.add', subOpcode: 0xae, kind: SimdOpKind.add);
    expect(s, getSimdOp(0xae));
    expect(s.hashCode, getSimdOp(0xae).hashCode);
    expect(s == getSimdOp(0xb1)!, isFalse);
    expect(s == 'not an op', isFalse);
  });

  test('returns null for unknown opcodes', () {
    expect(opcodeByCode(0xff), isNull);
  });

  test('test_total_count', () {
    expect(wasmOpcodeTable.length, greaterThanOrEqualTo(177),
        reason: 'Expected >= 177 opcodes (172 MVP + 5 sign-extension)');
  });

  test('test_get_opcode_i32_add_by_byte', () {
    final info = getOpcode(0x6a);
    expect(info, isNotNull, reason: '0x6A should be i32.add');
    expect(info!.name, 'i32.add');
  });

  test('test_get_opcode_i32_add_by_name', () {
    final info = getOpcodeByName('i32.add');
    expect(info, isNotNull, reason: 'i32.add should be found');
    expect(info!.opcode, 0x6a);
  });

  test('test_i32_add_stack_effects', () {
    final info = getOpcode(0x6a)!;
    expect(info.stackPop, 2, reason: 'i32.add should pop 2');
    expect(info.stackPush, 1, reason: 'i32.add should push 1');
  });

  test('test_i32_const_immediates', () {
    final info = getOpcode(0x41);
    expect(info, isNotNull, reason: '0x41 should be i32.const');
    expect(info!.name, 'i32.const');
    expect(info.immediates, ['i32']);
  });

  test('test_i32_load_immediates', () {
    final info = getOpcode(0x28);
    expect(info, isNotNull, reason: '0x28 should be i32.load');
    expect(info!.name, 'i32.load');
    expect(info.immediates, ['memarg']);
  });

  test('test_unknown_byte_returns_none', () {
    // 0x06..0x0A are unused in WASM 1.0 (except the two exceptions
    // opcodes at 0x08/0x0A, which 0x06 is not).
    expect(getOpcode(0x06), isNull, reason: '0x06 is not a valid opcode');
    expect(getOpcode(0xff), isNull, reason: '0xFF is not a valid opcode');
  });

  test('test_unknown_name_returns_none', () {
    expect(getOpcodeByName('i32.banana'), isNull);
    expect(getOpcodeByName(''), isNull);
  });

  test('test_all_bytes_unique', () {
    final seen = <int>{};
    for (final op in wasmOpcodeTable) {
      expect(seen.add(op.opcode), isTrue,
          reason: 'Duplicate opcode byte: ${op.opcode} (${op.name})');
    }
  });

  test('test_all_names_unique', () {
    final seen = <String>{};
    for (final op in wasmOpcodeTable) {
      expect(seen.add(op.name), isTrue,
          reason: 'Duplicate opcode name: ${op.name}');
    }
  });

  test('test_count_consistency', () {
    var nameCount = 0;
    for (final op in wasmOpcodeTable) {
      if (getOpcodeByName(op.name) != null) nameCount++;
    }
    expect(nameCount, wasmOpcodeTable.length,
        reason: 'Every name should be findable by getOpcodeByName');
  });

  test('test_categories', () {
    expect(getOpcode(0x00)!.category, 'control');
    expect(getOpcode(0x1a)!.category, 'parametric');
    expect(getOpcode(0x20)!.category, 'variable');
    expect(getOpcode(0x28)!.category, 'memory');
    expect(getOpcode(0x41)!.category, 'numeric_i32');
    expect(getOpcode(0x42)!.category, 'numeric_i64');
    expect(getOpcode(0x43)!.category, 'numeric_f32');
    expect(getOpcode(0x44)!.category, 'numeric_f64');
    expect(getOpcode(0xa7)!.category, 'conversion');
  });

  test('test_call_indirect_immediates', () {
    final info = getOpcode(0x11)!;
    expect(info.name, 'call_indirect');
    expect(info.immediates, ['typeidx', 'tableidx']);
    expect(info.stackPop, 1);
  });

  test('test_select_stack', () {
    final info = getOpcodeByName('select')!;
    expect(info.stackPop, 3);
    expect(info.stackPush, 1);
  });

  test('test_memory_grow_stack', () {
    final info = getOpcode(0x40)!;
    expect(info.name, 'memory.grow');
    expect(info.stackPop, 1);
    expect(info.stackPush, 1);
  });

  test('test_conversions_stack_effects', () {
    for (final op in wasmOpcodeTable.where((o) => o.category == 'conversion')) {
      expect(op.stackPop, 1, reason: '${op.name} should pop 1');
      expect(op.stackPush, 1, reason: '${op.name} should push 1');
      expect(op.immediates, isEmpty,
          reason: '${op.name} should have no immediates');
    }
  });

  test('test_f64_reinterpret_i64', () {
    final info = getOpcode(0xbf);
    expect(info, isNotNull, reason: '0xBF should be f64.reinterpret_i64');
    expect(info!.name, 'f64.reinterpret_i64');
  });

  test('test_sign_extension_opcodes', () {
    final expected = [
      (0xc0, 'i32.extend8_s'),
      (0xc1, 'i32.extend16_s'),
      (0xc2, 'i64.extend8_s'),
      (0xc3, 'i64.extend16_s'),
      (0xc4, 'i64.extend32_s'),
    ];
    for (final (byte, name) in expected) {
      final byByte = getOpcode(byte);
      expect(byByte, isNotNull, reason: '$byte should be $name');
      expect(byByte!.name, name);
      final byName = getOpcodeByName(name);
      expect(byName, isNotNull, reason: '$name should be found');
      expect(byName!.opcode, byte);
    }
  });

  test('test_reference_types_opcodes', () {
    final tableGet = getOpcode(0x25);
    expect(tableGet, isNotNull, reason: '0x25 should be table.get');
    expect(tableGet!.name, 'table.get');
    expect(tableGet.immediates, ['tableidx']);
    expect(tableGet.stackPop, 1);
    expect(tableGet.stackPush, 1);

    final tableSet = getOpcode(0x26);
    expect(tableSet, isNotNull, reason: '0x26 should be table.set');
    expect(tableSet!.name, 'table.set');
    expect(tableSet.immediates, ['tableidx']);
    expect(tableSet.stackPop, 2);
    expect(tableSet.stackPush, 0);

    final refFunc = getOpcode(0xd2);
    expect(refFunc, isNotNull, reason: '0xD2 should be ref.func');
    expect(refFunc!.name, 'ref.func');
    expect(refFunc.immediates, ['funcidx']);
    expect(refFunc.stackPop, 0);
    expect(refFunc.stackPush, 1);

    expect(getOpcodeByName('table.get')?.opcode, 0x25);
    expect(getOpcodeByName('table.set')?.opcode, 0x26);
    expect(getOpcodeByName('ref.func')?.opcode, 0xd2);

    expect(getOpcode(0xd0), isNull,
        reason: 'ref.null is intentionally not in this table');
    expect(getOpcode(0xd1), isNull,
        reason: 'ref.is_null is intentionally not in this table');
  });

  test('test_tail_call_opcodes', () {
    final returnCall = getOpcode(0x12);
    expect(returnCall, isNotNull, reason: '0x12 should be return_call');
    expect(returnCall!.name, 'return_call');
    expect(returnCall.immediates, ['funcidx']);

    final returnCallIndirect = getOpcode(0x13);
    expect(returnCallIndirect, isNotNull,
        reason: '0x13 should be return_call_indirect');
    expect(returnCallIndirect!.name, 'return_call_indirect');
    expect(returnCallIndirect.immediates, ['typeidx', 'tableidx']);

    expect(getOpcodeByName('return_call')?.opcode, 0x12);
    expect(getOpcodeByName('return_call_indirect')?.opcode, 0x13);
  });

  test('atomic_ops_table_has_the_expected_count_and_no_duplicates', () {
    // notify + wait32 + wait64 + fence + 7 loads + 7 stores + (6 RMW
    // op kinds + cmpxchg = 7 op kinds) * 7 width variants each =
    // 3 + 1 + 7 + 7 + 49 = 67.
    expect(wasmAtomicTable.length, 3 + 1 + 7 + 7 + 7 * 7);

    final seenBytes = <int>{};
    final seenNames = <String>{};
    for (final op in wasmAtomicTable) {
      expect(seenBytes.add(op.subOpcode), isTrue,
          reason: 'duplicate sub-opcode byte ${op.subOpcode} (${op.name})');
      expect(seenNames.add(op.name), isTrue,
          reason: 'duplicate name ${op.name}');
    }
  });

  test('atomic_ops_byte_range_is_contiguous_and_matches_the_spec', () {
    // notify/wait32/wait64/fence at 0x00-0x03, loads+stores
    // 0x10-0x1D, RMW+cmpxchg 0x1E-0x4E.
    for (var byte = 0x00; byte <= 0x03; byte++) {
      expect(getAtomicOp(byte), isNotNull,
          reason: 'sub-opcode $byte should be a defined sync op');
    }
    for (var byte = 0x10; byte <= 0x4e; byte++) {
      expect(getAtomicOp(byte), isNotNull,
          reason: 'sub-opcode $byte should be a defined atomic op');
    }
    for (var byte = 0x04; byte <= 0x0f; byte++) {
      expect(getAtomicOp(byte), isNull,
          reason: 'sub-opcode $byte is a real gap, not assigned');
    }
  });

  test('atomic_ops_spot_check_loads_stores_rmw_cmpxchg', () {
    final load = getAtomicOp(0x10);
    expect(load, isNotNull, reason: '0x10');
    expect(load!.name, 'i32.atomic.load');
    expect(load.kind, AtomicOpKind.load);
    expect(load.valueType, ValueType.i32);
    expect(load.naturalAlign, 4);

    final store8 = getAtomicOp(0x1b);
    expect(store8, isNotNull, reason: '0x1B');
    expect(store8!.name, 'i64.atomic.store8');
    expect(store8.kind, AtomicOpKind.store);
    expect(store8.valueType, ValueType.i64);
    expect(store8.naturalAlign, 1);

    final rmwAdd = getAtomicOp(0x1e);
    expect(rmwAdd, isNotNull, reason: '0x1E');
    expect(rmwAdd!.name, 'i32.atomic.rmw.add');
    expect(rmwAdd.kind, AtomicOpKind.rmw);

    final cmpxchg = getAtomicOp(0x4e);
    expect(cmpxchg, isNotNull, reason: '0x4E');
    expect(cmpxchg!.name, 'i64.atomic.rmw32.cmpxchg_u');
    expect(cmpxchg.kind, AtomicOpKind.cmpxchg);
    expect(cmpxchg.valueType, ValueType.i64);
    expect(cmpxchg.naturalAlign, 4);

    final fence = getAtomicOp(0x03);
    expect(fence, isNotNull, reason: '0x03');
    expect(fence!.kind, AtomicOpKind.fence);
    expect(fence.valueType, isNull);

    expect(getAtomicOpByName('i32.atomic.load')?.subOpcode, 0x10);
    expect(getAtomicOpByName('i64.atomic.rmw32.cmpxchg_u')?.subOpcode, 0x4e);
  });

  test('atomic_ops_notify_and_wait_are_present_with_correct_shapes', () {
    final notify = getAtomicOp(0x00);
    expect(notify, isNotNull, reason: '0x00');
    expect(notify!.name, 'memory.atomic.notify');
    expect(notify.kind, AtomicOpKind.notify);
    expect(notify.valueType, isNull);

    final wait32 = getAtomicOp(0x01);
    expect(wait32, isNotNull, reason: '0x01');
    expect(wait32!.name, 'memory.atomic.wait32');
    expect(wait32.kind, AtomicOpKind.wait);
    expect(wait32.valueType, ValueType.i32);

    final wait64 = getAtomicOp(0x02);
    expect(wait64, isNotNull, reason: '0x02');
    expect(wait64!.name, 'memory.atomic.wait64');
    expect(wait64.kind, AtomicOpKind.wait);
    expect(wait64.valueType, ValueType.i64);

    expect(getAtomicOpByName('memory.atomic.notify')?.subOpcode, 0x00);
  });

  test('simd_ops_table_has_the_expected_250_entries_and_no_duplicates', () {
    expect(wasmSimdTable.length, 252);

    final seenSubOpcodes = <int>{};
    final seenNames = <String>{};
    for (final op in wasmSimdTable) {
      expect(seenSubOpcodes.add(op.subOpcode), isTrue,
          reason: 'duplicate sub-opcode ${op.subOpcode} (${op.name})');
      expect(seenNames.add(op.name), isTrue,
          reason: 'duplicate name ${op.name}');
    }
  });

  test('simd_ops_have_the_real_verified_sub_opcode_values', () {
    final v128Const = getSimdOp(0x0c);
    expect(v128Const, isNotNull, reason: '0x0C should be v128.const');
    expect(v128Const!.name, 'v128.const');
    expect(v128Const.kind, SimdOpKind.v128Const);

    final splat = getSimdOp(0x11);
    expect(splat, isNotNull, reason: '0x11 should be i32x4.splat');
    expect(splat!.name, 'i32x4.splat');
    expect(splat.kind, SimdOpKind.splat);

    final eq = getSimdOp(0x37);
    expect(eq, isNotNull, reason: '0x37 should be i32x4.eq');
    expect(eq!.name, 'i32x4.eq');
    expect(eq.kind, SimdOpKind.eq);

    final extractLane = getSimdOp(0x1b);
    expect(extractLane, isNotNull, reason: '0x1B should be i32x4.extract_lane');
    expect(extractLane!.name, 'i32x4.extract_lane');
    expect(extractLane.kind, SimdOpKind.extractLane);

    // i32x4.add's real sub-opcode is 174 (0xAE) — deliberately >= 128.
    final add = getSimdOp(174);
    expect(add, isNotNull, reason: '174 (0xAE) should be i32x4.add');
    expect(add!.name, 'i32x4.add');
    expect(add.kind, SimdOpKind.add);
    expect(add.subOpcode, 0xae);

    expect(getSimdOpByName('i32x4.add')?.subOpcode, 174);
  });

  test('simd_rounding_family_has_the_real_verified_sub_opcode_values', () {
    SimdOpInfo check(int sub, String name, SimdOpKind kind) {
      final op = getSimdOp(sub);
      expect(op, isNotNull, reason: '$sub should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      return op;
    }

    check(0x67, 'f32x4.ceil', SimdOpKind.ceilF32x4);
    check(0x68, 'f32x4.floor', SimdOpKind.floorF32x4);
    check(0x69, 'f32x4.trunc', SimdOpKind.truncF32x4);
    check(0x6a, 'f32x4.nearest', SimdOpKind.nearestF32x4);
    check(0x74, 'f64x2.ceil', SimdOpKind.ceilF64x2);
    check(0x75, 'f64x2.floor', SimdOpKind.floorF64x2);
    check(0x7a, 'f64x2.trunc', SimdOpKind.truncF64x2);
    final nearest = check(0x94, 'f64x2.nearest', SimdOpKind.nearestF64x2);
    expect(nearest.subOpcode, 0x94);

    expect(getSimdOpByName('f64x2.nearest')?.subOpcode, 148);

    for (final (name, subOpcode) in [
      ('f32x4.ceil', 0x67),
      ('f32x4.floor', 0x68),
      ('f32x4.trunc', 0x69),
      ('f32x4.nearest', 0x6a),
      ('f64x2.ceil', 0x74),
      ('f64x2.floor', 0x75),
      ('f64x2.trunc', 0x7a),
      ('f64x2.nearest', 0x94),
    ]) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should decode');
      expect(op!.name, name, reason: 'sub-opcode $subOpcode should be $name');
    }
  });

  test('simd_op_unknown_sub_opcode_returns_none', () {
    expect(getSimdOp(0xffff), isNull);
    expect(getSimdOpByName('i8x16.definitely_not_a_real_simd_op'), isNull);
  });

  test('simd_i8x16_shuffle_has_the_real_verified_sub_opcode_value', () {
    final op = getSimdOp(0x0d);
    expect(op, isNotNull, reason: '0x0D should be i8x16.shuffle');
    expect(op!.name, 'i8x16.shuffle');
    expect(op.kind, SimdOpKind.shuffle);
    expect(getSimdOpByName('i8x16.shuffle')?.subOpcode, 0x0d);

    expect(getSimdOp(0x0c)?.name, 'v128.const');
    expect(getSimdOp(0x0e)?.name, 'i8x16.swizzle');
  });

  test('simd_i16x8_q15mulr_sat_s_has_the_real_verified_sub_opcode_value', () {
    final op = getSimdOp(0x82);
    expect(op, isNotNull, reason: '0x82 should be i16x8.q15mulr_sat_s');
    expect(op!.name, 'i16x8.q15mulr_sat_s');
    expect(op.kind, SimdOpKind.q15mulrSatI16x8S);
    expect(getSimdOpByName('i16x8.q15mulr_sat_s')?.subOpcode, 0x82);
  });

  test('simd_relaxed_swizzle_has_the_real_verified_sub_opcode_value', () {
    final op = getSimdOp(0x100);
    expect(op, isNotNull, reason: '0x100 should be i8x16.relaxed_swizzle');
    expect(op!.name, 'i8x16.relaxed_swizzle');
    expect(op.kind, SimdOpKind.relaxedSwizzle);
    expect(getSimdOpByName('i8x16.relaxed_swizzle')?.subOpcode, 0x100);
  });

  test('simd_relaxed_q15mulr_s_has_the_real_verified_sub_opcode_value', () {
    final op = getSimdOp(0x111);
    expect(op, isNotNull, reason: '0x111 should be i16x8.relaxed_q15mulr_s');
    expect(op!.name, 'i16x8.relaxed_q15mulr_s');
    expect(op.kind, SimdOpKind.relaxedQ15mulrI16x8S);
    expect(getSimdOpByName('i16x8.relaxed_q15mulr_s')?.subOpcode, 0x111);
  });

  test('simd_relaxed_min_max_have_the_real_verified_sub_opcode_values', () {
    final min32 = getSimdOp(0x10d);
    expect(min32, isNotNull, reason: '0x10d should be f32x4.relaxed_min');
    expect(min32!.name, 'f32x4.relaxed_min');
    expect(min32.kind, SimdOpKind.relaxedMinF32x4);
    expect(getSimdOpByName('f32x4.relaxed_min')?.subOpcode, 0x10d);

    final max32 = getSimdOp(0x10e);
    expect(max32, isNotNull, reason: '0x10e should be f32x4.relaxed_max');
    expect(max32!.name, 'f32x4.relaxed_max');
    expect(max32.kind, SimdOpKind.relaxedMaxF32x4);
    expect(getSimdOpByName('f32x4.relaxed_max')?.subOpcode, 0x10e);

    final min64 = getSimdOp(0x10f);
    expect(min64, isNotNull, reason: '0x10f should be f64x2.relaxed_min');
    expect(min64!.name, 'f64x2.relaxed_min');
    expect(min64.kind, SimdOpKind.relaxedMinF64x2);
    expect(getSimdOpByName('f64x2.relaxed_min')?.subOpcode, 0x10f);

    final max64 = getSimdOp(0x110);
    expect(max64, isNotNull, reason: '0x110 should be f64x2.relaxed_max');
    expect(max64!.name, 'f64x2.relaxed_max');
    expect(max64.kind, SimdOpKind.relaxedMaxF64x2);
    expect(getSimdOpByName('f64x2.relaxed_max')?.subOpcode, 0x110);
  });

  test('simd_relaxed_laneselect_has_the_real_verified_sub_opcode_values', () {
    final i8 = getSimdOp(0x109);
    expect(i8, isNotNull, reason: '0x109 should be i8x16.relaxed_laneselect');
    expect(i8!.name, 'i8x16.relaxed_laneselect');
    expect(i8.kind, SimdOpKind.relaxedLaneselectI8x16);
    expect(getSimdOpByName('i8x16.relaxed_laneselect')?.subOpcode, 0x109);

    final i16 = getSimdOp(0x10a);
    expect(i16, isNotNull, reason: '0x10a should be i16x8.relaxed_laneselect');
    expect(i16!.name, 'i16x8.relaxed_laneselect');
    expect(i16.kind, SimdOpKind.relaxedLaneselectI16x8);
    expect(getSimdOpByName('i16x8.relaxed_laneselect')?.subOpcode, 0x10a);

    final i32 = getSimdOp(0x10b);
    expect(i32, isNotNull, reason: '0x10b should be i32x4.relaxed_laneselect');
    expect(i32!.name, 'i32x4.relaxed_laneselect');
    expect(i32.kind, SimdOpKind.relaxedLaneselectI32x4);
    expect(getSimdOpByName('i32x4.relaxed_laneselect')?.subOpcode, 0x10b);

    final i64 = getSimdOp(0x10c);
    expect(i64, isNotNull, reason: '0x10c should be i64x2.relaxed_laneselect');
    expect(i64!.name, 'i64x2.relaxed_laneselect');
    expect(i64.kind, SimdOpKind.relaxedLaneselectI64x2);
    expect(getSimdOpByName('i64x2.relaxed_laneselect')?.subOpcode, 0x10c);
  });

  test('simd_relaxed_madd_nmadd_have_the_real_verified_sub_opcode_values', () {
    final madd32 = getSimdOp(0x105);
    expect(madd32, isNotNull, reason: '0x105 should be f32x4.relaxed_madd');
    expect(madd32!.name, 'f32x4.relaxed_madd');
    expect(madd32.kind, SimdOpKind.relaxedMaddF32x4);
    expect(getSimdOpByName('f32x4.relaxed_madd')?.subOpcode, 0x105);

    final nmadd32 = getSimdOp(0x106);
    expect(nmadd32, isNotNull, reason: '0x106 should be f32x4.relaxed_nmadd');
    expect(nmadd32!.name, 'f32x4.relaxed_nmadd');
    expect(nmadd32.kind, SimdOpKind.relaxedNmaddF32x4);
    expect(getSimdOpByName('f32x4.relaxed_nmadd')?.subOpcode, 0x106);

    final madd64 = getSimdOp(0x107);
    expect(madd64, isNotNull, reason: '0x107 should be f64x2.relaxed_madd');
    expect(madd64!.name, 'f64x2.relaxed_madd');
    expect(madd64.kind, SimdOpKind.relaxedMaddF64x2);
    expect(getSimdOpByName('f64x2.relaxed_madd')?.subOpcode, 0x107);

    final nmadd64 = getSimdOp(0x108);
    expect(nmadd64, isNotNull, reason: '0x108 should be f64x2.relaxed_nmadd');
    expect(nmadd64!.name, 'f64x2.relaxed_nmadd');
    expect(nmadd64.kind, SimdOpKind.relaxedNmaddF64x2);
    expect(getSimdOpByName('f64x2.relaxed_nmadd')?.subOpcode, 0x108);
  });

  test('simd_relaxed_dot_product_has_the_real_verified_sub_opcode_values', () {
    final dot16 = getSimdOp(0x112);
    expect(dot16, isNotNull,
        reason: '0x112 should be i16x8.relaxed_dot_i8x16_i7x16_s');
    expect(dot16!.name, 'i16x8.relaxed_dot_i8x16_i7x16_s');
    expect(dot16.kind, SimdOpKind.relaxedDotI8x16I7x16S);
    expect(
      getSimdOpByName('i16x8.relaxed_dot_i8x16_i7x16_s')?.subOpcode,
      0x112,
    );

    final dot32add = getSimdOp(0x113);
    expect(dot32add, isNotNull,
        reason: '0x113 should be i32x4.relaxed_dot_i8x16_i7x16_add_s');
    expect(dot32add!.name, 'i32x4.relaxed_dot_i8x16_i7x16_add_s');
    expect(dot32add.kind, SimdOpKind.relaxedDotI8x16I7x16AddS);
    expect(
      getSimdOpByName('i32x4.relaxed_dot_i8x16_i7x16_add_s')?.subOpcode,
      0x113,
    );
  });
  test(
      'simd_i32x4_arith_and_cmp_widening_has_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('i32x4.ne', 0x38, SimdOpKind.ne),
      ('i32x4.lt_s', 0x39, SimdOpKind.ltS),
      ('i32x4.lt_u', 0x3A, SimdOpKind.ltU),
      ('i32x4.gt_s', 0x3B, SimdOpKind.gtS),
      ('i32x4.gt_u', 0x3C, SimdOpKind.gtU),
      ('i32x4.le_s', 0x3D, SimdOpKind.leS),
      ('i32x4.le_u', 0x3E, SimdOpKind.leU),
      ('i32x4.ge_s', 0x3F, SimdOpKind.geS),
      ('i32x4.ge_u', 0x40, SimdOpKind.geU),
      ('i32x4.neg', 0xA1, SimdOpKind.neg),
      ('i32x4.sub', 0xB1, SimdOpKind.sub),
      ('i32x4.mul', 0xB5, SimdOpKind.mul),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test('simd_i32x4_arith2_widening_has_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('i32x4.abs', 0xA0, SimdOpKind.abs),
      ('i32x4.min_s', 0xB6, SimdOpKind.minS),
      ('i32x4.min_u', 0xB7, SimdOpKind.minU),
      ('i32x4.max_s', 0xB8, SimdOpKind.maxS),
      ('i32x4.max_u', 0xB9, SimdOpKind.maxU),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test('simd_i32x4_from_i16x8_widening_has_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('i32x4.extadd_pairwise_i16x8_s', 0x7E, SimdOpKind.extaddPairwiseI16x8S),
      ('i32x4.extadd_pairwise_i16x8_u', 0x7F, SimdOpKind.extaddPairwiseI16x8U),
      ('i32x4.dot_i16x8_s', 0xBA, SimdOpKind.dotI16x8S),
      ('i32x4.extmul_low_i16x8_s', 0xBC, SimdOpKind.extmulLowI16x8S),
      ('i32x4.extmul_high_i16x8_s', 0xBD, SimdOpKind.extmulHighI16x8S),
      ('i32x4.extmul_low_i16x8_u', 0xBE, SimdOpKind.extmulLowI16x8U),
      ('i32x4.extmul_high_i16x8_u', 0xBF, SimdOpKind.extmulHighI16x8U),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test('simd_i8x16_first_slice_has_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('i8x16.neg', 0x61, SimdOpKind.negI8x16),
      ('i8x16.add', 0x6E, SimdOpKind.addI8x16),
      ('i8x16.sub', 0x71, SimdOpKind.subI8x16),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
    expect(getSimdOpByName('i8x16.mul'), isNull,
        reason: 'WASM SIMD defines no i8x16.mul');
  });

  test('simd_i16x8_first_slice_has_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('i16x8.neg', 0x81, SimdOpKind.negI16x8),
      ('i16x8.add', 0x8E, SimdOpKind.addI16x8),
      ('i16x8.sub', 0x91, SimdOpKind.subI16x8),
      ('i16x8.mul', 0x95, SimdOpKind.mulI16x8),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test('simd_i16x8_cmp_family_has_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('i16x8.eq', 0x2D, SimdOpKind.eqI16x8),
      ('i16x8.ne', 0x2E, SimdOpKind.neI16x8),
      ('i16x8.lt_s', 0x2F, SimdOpKind.ltSI16x8),
      ('i16x8.lt_u', 0x30, SimdOpKind.ltUI16x8),
      ('i16x8.gt_s', 0x31, SimdOpKind.gtSI16x8),
      ('i16x8.gt_u', 0x32, SimdOpKind.gtUI16x8),
      ('i16x8.le_s', 0x33, SimdOpKind.leSI16x8),
      ('i16x8.le_u', 0x34, SimdOpKind.leUI16x8),
      ('i16x8.ge_s', 0x35, SimdOpKind.geSI16x8),
      ('i16x8.ge_u', 0x36, SimdOpKind.geUI16x8),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test('simd_i8x16_cmp_family_has_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('i8x16.eq', 0x23, SimdOpKind.eqI8x16),
      ('i8x16.ne', 0x24, SimdOpKind.neI8x16),
      ('i8x16.lt_s', 0x25, SimdOpKind.ltSI8x16),
      ('i8x16.lt_u', 0x26, SimdOpKind.ltUI8x16),
      ('i8x16.gt_s', 0x27, SimdOpKind.gtSI8x16),
      ('i8x16.gt_u', 0x28, SimdOpKind.gtUI8x16),
      ('i8x16.le_s', 0x29, SimdOpKind.leSI8x16),
      ('i8x16.le_u', 0x2A, SimdOpKind.leUI8x16),
      ('i8x16.ge_s', 0x2B, SimdOpKind.geSI8x16),
      ('i8x16.ge_u', 0x2C, SimdOpKind.geUI8x16),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test('simd_i8x16_arith2_family_has_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('i8x16.abs', 0x60, SimdOpKind.absI8x16),
      ('i8x16.popcnt', 0x62, SimdOpKind.popcntI8x16),
      ('i8x16.min_s', 0x76, SimdOpKind.minSI8x16),
      ('i8x16.min_u', 0x77, SimdOpKind.minUI8x16),
      ('i8x16.max_s', 0x78, SimdOpKind.maxSI8x16),
      ('i8x16.max_u', 0x79, SimdOpKind.maxUI8x16),
      ('i8x16.avgr_u', 0x7B, SimdOpKind.avgrUI8x16),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test('simd_i16x8_arith2_family_has_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('i16x8.abs', 0x80, SimdOpKind.absI16x8),
      ('i16x8.min_s', 0x96, SimdOpKind.minSI16x8),
      ('i16x8.min_u', 0x97, SimdOpKind.minUI16x8),
      ('i16x8.max_s', 0x98, SimdOpKind.maxSI16x8),
      ('i16x8.max_u', 0x99, SimdOpKind.maxUI16x8),
      ('i16x8.avgr_u', 0x9B, SimdOpKind.avgrUI16x8),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test(
      'simd_i16x8_from_i8x16_widening_family_has_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('i16x8.extadd_pairwise_i8x16_s', 0x7C, SimdOpKind.extaddPairwiseI8x16S),
      ('i16x8.extadd_pairwise_i8x16_u', 0x7D, SimdOpKind.extaddPairwiseI8x16U),
      ('i16x8.extmul_low_i8x16_s', 0x9C, SimdOpKind.extmulLowI8x16S),
      ('i16x8.extmul_high_i8x16_s', 0x9D, SimdOpKind.extmulHighI8x16S),
      ('i16x8.extmul_low_i8x16_u', 0x9E, SimdOpKind.extmulLowI8x16U),
      ('i16x8.extmul_high_i8x16_u', 0x9F, SimdOpKind.extmulHighI8x16U),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test('simd_bitwise_family_has_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('v128.not', 0x4D, SimdOpKind.not),
      ('v128.and', 0x4E, SimdOpKind.and),
      ('v128.andnot', 0x4F, SimdOpKind.andNot),
      ('v128.or', 0x50, SimdOpKind.or),
      ('v128.xor', 0x51, SimdOpKind.xor),
      ('v128.bitselect', 0x52, SimdOpKind.bitselect),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test(
      'simd_boolean_reduction_and_bitmask_family_has_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('v128.any_true', 0x53, SimdOpKind.anyTrue),
      ('i8x16.all_true', 0x63, SimdOpKind.allTrueI8x16),
      ('i8x16.bitmask', 0x64, SimdOpKind.bitmaskI8x16),
      ('i16x8.all_true', 0x83, SimdOpKind.allTrueI16x8),
      ('i16x8.bitmask', 0x84, SimdOpKind.bitmaskI16x8),
      ('i32x4.all_true', 0xA3, SimdOpKind.allTrueI32x4),
      ('i32x4.bitmask', 0xA4, SimdOpKind.bitmaskI32x4),
      ('i64x2.all_true', 0xC3, SimdOpKind.allTrueI64x2),
      ('i64x2.bitmask', 0xC4, SimdOpKind.bitmaskI64x2),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test(
      'simd_i64x2_arith_and_cmp_family_has_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('i64x2.abs', 0xC0, SimdOpKind.absI64x2),
      ('i64x2.neg', 0xC1, SimdOpKind.negI64x2),
      ('i64x2.add', 0xCE, SimdOpKind.addI64x2),
      ('i64x2.sub', 0xD1, SimdOpKind.subI64x2),
      ('i64x2.mul', 0xD5, SimdOpKind.mulI64x2),
      ('i64x2.eq', 0xD6, SimdOpKind.eqI64x2),
      ('i64x2.ne', 0xD7, SimdOpKind.neI64x2),
      ('i64x2.lt_s', 0xD8, SimdOpKind.ltSI64x2),
      ('i64x2.gt_s', 0xD9, SimdOpKind.gtSI64x2),
      ('i64x2.le_s', 0xDA, SimdOpKind.leSI64x2),
      ('i64x2.ge_s', 0xDB, SimdOpKind.geSI64x2),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test('simd_shift_family_has_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('i8x16.shl', 0x6B, SimdOpKind.shlI8x16),
      ('i8x16.shr_s', 0x6C, SimdOpKind.shrSI8x16),
      ('i8x16.shr_u', 0x6D, SimdOpKind.shrUI8x16),
      ('i16x8.shl', 0x8B, SimdOpKind.shlI16x8),
      ('i16x8.shr_s', 0x8C, SimdOpKind.shrSI16x8),
      ('i16x8.shr_u', 0x8D, SimdOpKind.shrUI16x8),
      ('i32x4.shl', 0xAB, SimdOpKind.shlI32x4),
      ('i32x4.shr_s', 0xAC, SimdOpKind.shrSI32x4),
      ('i32x4.shr_u', 0xAD, SimdOpKind.shrUI32x4),
      ('i64x2.shl', 0xCB, SimdOpKind.shlI64x2),
      ('i64x2.shr_s', 0xCC, SimdOpKind.shrSI64x2),
      ('i64x2.shr_u', 0xCD, SimdOpKind.shrUI64x2),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test('simd_load_and_store_have_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('v128.load', 0x00, SimdOpKind.load),
      ('v128.store', 0x0B, SimdOpKind.store),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test('simd_splat_family_has_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('i8x16.splat', 0x0F, SimdOpKind.splatI8x16),
      ('i16x8.splat', 0x10, SimdOpKind.splatI16x8),
      ('i64x2.splat', 0x12, SimdOpKind.splatI64x2),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test('simd_float_splat_family_has_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('f32x4.splat', 0x13, SimdOpKind.splatF32x4),
      ('f64x2.splat', 0x14, SimdOpKind.splatF64x2),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test(
      'simd_i8x16_swizzle_and_lane_family_has_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('i8x16.swizzle', 0x0E, SimdOpKind.swizzle),
      ('i8x16.extract_lane_s', 0x15, SimdOpKind.extractLaneI8x16S),
      ('i8x16.extract_lane_u', 0x16, SimdOpKind.extractLaneI8x16U),
      ('i8x16.replace_lane', 0x17, SimdOpKind.replaceLaneI8x16),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test(
      'simd_extract_replace_lane_family_pr37_has_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('i16x8.extract_lane_s', 0x18, SimdOpKind.extractLaneI16x8S),
      ('i16x8.extract_lane_u', 0x19, SimdOpKind.extractLaneI16x8U),
      ('i16x8.replace_lane', 0x1A, SimdOpKind.replaceLaneI16x8),
      ('i32x4.replace_lane', 0x1C, SimdOpKind.replaceLaneI32x4),
      ('i64x2.extract_lane', 0x1D, SimdOpKind.extractLaneI64x2),
      ('i64x2.replace_lane', 0x1E, SimdOpKind.replaceLaneI64x2),
      ('f32x4.extract_lane', 0x1F, SimdOpKind.extractLaneF32x4),
      ('f32x4.replace_lane', 0x20, SimdOpKind.replaceLaneF32x4),
      ('f64x2.extract_lane', 0x21, SimdOpKind.extractLaneF64x2),
      ('f64x2.replace_lane', 0x22, SimdOpKind.replaceLaneF64x2),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test('simd_f32x4_arith3_family_has_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('f32x4.abs', 0xE0, SimdOpKind.absF32x4),
      ('f32x4.mul', 0xE6, SimdOpKind.mulF32x4),
      ('f32x4.min', 0xE8, SimdOpKind.minF32x4),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test('simd_f32x4_arith_family_has_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('f32x4.neg', 0xE1, SimdOpKind.negF32x4),
      ('f32x4.sqrt', 0xE3, SimdOpKind.sqrtF32x4),
      ('f32x4.add', 0xE4, SimdOpKind.addF32x4),
      ('f32x4.sub', 0xE5, SimdOpKind.subF32x4),
      ('f32x4.div', 0xE7, SimdOpKind.divF32x4),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test('simd_f32x4_cmp_family_has_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('f32x4.eq', 0x41, SimdOpKind.eqF32x4),
      ('f32x4.ne', 0x42, SimdOpKind.neF32x4),
      ('f32x4.lt', 0x43, SimdOpKind.ltF32x4),
      ('f32x4.gt', 0x44, SimdOpKind.gtF32x4),
      ('f32x4.le', 0x45, SimdOpKind.leF32x4),
      ('f32x4.ge', 0x46, SimdOpKind.geF32x4),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test(
      'simd_i32x4_f32x4_conversion_family_has_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('i32x4.trunc_sat_f32x4_s', 0xF8, SimdOpKind.truncSatF32x4S),
      ('i32x4.trunc_sat_f32x4_u', 0xF9, SimdOpKind.truncSatF32x4U),
      ('f32x4.convert_i32x4_s', 0xFA, SimdOpKind.convertI32x4S),
      ('f32x4.convert_i32x4_u', 0xFB, SimdOpKind.convertI32x4U),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test(
      'simd_i64x2_from_i32x4_widening_family_has_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('i64x2.extmul_low_i32x4_s', 0xDC, SimdOpKind.extmulLowI64x2S),
      ('i64x2.extmul_high_i32x4_s', 0xDD, SimdOpKind.extmulHighI64x2S),
      ('i64x2.extmul_low_i32x4_u', 0xDE, SimdOpKind.extmulLowI64x2U),
      ('i64x2.extmul_high_i32x4_u', 0xDF, SimdOpKind.extmulHighI64x2U),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
    expect(getSimdOpByName('i64x2.dot_i32x4_s'), isNull,
        reason: 'WASM SIMD defines no i64x2.dot_i32x4_s');
  });

  test(
      'simd_i32x4_trunc_sat_f64x2_zero_family_has_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('i32x4.trunc_sat_f64x2_s_zero', 0xFC, SimdOpKind.truncSatF64x2SZero),
      ('i32x4.trunc_sat_f64x2_u_zero', 0xFD, SimdOpKind.truncSatF64x2UZero),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test(
      'simd_extend_low_high_widening_family_has_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('i16x8.extend_low_i8x16_s', 0x87, SimdOpKind.extendLowI8x16S),
      ('i16x8.extend_high_i8x16_s', 0x88, SimdOpKind.extendHighI8x16S),
      ('i16x8.extend_low_i8x16_u', 0x89, SimdOpKind.extendLowI8x16U),
      ('i16x8.extend_high_i8x16_u', 0x8A, SimdOpKind.extendHighI8x16U),
      ('i32x4.extend_low_i16x8_s', 0xA7, SimdOpKind.extendLowI16x8S),
      ('i32x4.extend_high_i16x8_s', 0xA8, SimdOpKind.extendHighI16x8S),
      ('i32x4.extend_low_i16x8_u', 0xA9, SimdOpKind.extendLowI16x8U),
      ('i32x4.extend_high_i16x8_u', 0xAA, SimdOpKind.extendHighI16x8U),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test(
      'simd_i64x2_extend_low_high_widening_family_has_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('i64x2.extend_low_i32x4_s', 0xC7, SimdOpKind.extendLowI32x4S),
      ('i64x2.extend_high_i32x4_s', 0xC8, SimdOpKind.extendHighI32x4S),
      ('i64x2.extend_low_i32x4_u', 0xC9, SimdOpKind.extendLowI32x4U),
      ('i64x2.extend_high_i32x4_u', 0xCA, SimdOpKind.extendHighI32x4U),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test('simd_narrow_saturating_family_has_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('i8x16.narrow_i16x8_s', 0x65, SimdOpKind.narrowI16x8S),
      ('i8x16.narrow_i16x8_u', 0x66, SimdOpKind.narrowI16x8U),
      ('i16x8.narrow_i32x4_s', 0x85, SimdOpKind.narrowI32x4S),
      ('i16x8.narrow_i32x4_u', 0x86, SimdOpKind.narrowI32x4U),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test(
      'simd_promote_demote_convert_low_family_has_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('f32x4.demote_f64x2_zero', 0x5E, SimdOpKind.demoteF64x2Zero),
      ('f64x2.promote_low_f32x4', 0x5F, SimdOpKind.promoteLowF32x4),
      ('f64x2.convert_low_i32x4_s', 0xFE, SimdOpKind.convertLowI32x4S),
      ('f64x2.convert_low_i32x4_u', 0xFF, SimdOpKind.convertLowI32x4U),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
  });

  test('simd_f64x2_arith_family_has_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('f64x2.neg', 0xED, SimdOpKind.negF64x2),
      ('f64x2.sqrt', 0xEF, SimdOpKind.sqrtF64x2),
      ('f64x2.add', 0xF0, SimdOpKind.addF64x2),
      ('f64x2.sub', 0xF1, SimdOpKind.subF64x2),
      ('f64x2.mul', 0xF2, SimdOpKind.mulF64x2),
      ('f64x2.div', 0xF3, SimdOpKind.divF64x2),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
    expect(getSimdOp(0xee), isNull,
        reason: '0xEE is an unassigned gap between f64x2.neg and f64x2.sqrt');
  });

  test('simd_f64x2_cmp_family_has_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('f64x2.eq', 0x47, SimdOpKind.eqF64x2),
      ('f64x2.ne', 0x48, SimdOpKind.neF64x2),
      ('f64x2.lt', 0x49, SimdOpKind.ltF64x2),
      ('f64x2.gt', 0x4A, SimdOpKind.gtF64x2),
      ('f64x2.le', 0x4B, SimdOpKind.leF64x2),
      ('f64x2.ge', 0x4C, SimdOpKind.geF64x2),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
    for (var sub = 0x41; sub <= 0x46; sub++) {
      final op = getSimdOp(sub)!;
      expect(op.name.startsWith('f32x4.'), isTrue,
          reason: "$sub should still be an f32x4 op, got ${op.name}");
    }
    expect(getSimdOp(0x4d)?.name, 'v128.not');
  });

  test('simd_sat_add_sub_family_has_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('i8x16.add_sat_s', 0x6F, SimdOpKind.addSatI8x16S),
      ('i8x16.add_sat_u', 0x70, SimdOpKind.addSatI8x16U),
      ('i8x16.sub_sat_s', 0x72, SimdOpKind.subSatI8x16S),
      ('i8x16.sub_sat_u', 0x73, SimdOpKind.subSatI8x16U),
      ('i16x8.add_sat_s', 0x8F, SimdOpKind.addSatI16x8S),
      ('i16x8.add_sat_u', 0x90, SimdOpKind.addSatI16x8U),
      ('i16x8.sub_sat_s', 0x92, SimdOpKind.subSatI16x8S),
      ('i16x8.sub_sat_u', 0x93, SimdOpKind.subSatI16x8U),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
    expect(getSimdOp(0x6e)?.name, 'i8x16.add');
    expect(getSimdOp(0x71)?.name, 'i8x16.sub');
    expect(getSimdOp(0x8e)?.name, 'i16x8.add');
    expect(getSimdOp(0x91)?.name, 'i16x8.sub');
  });

  test('simd_f32x4_max_pmin_pmax_have_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('f32x4.max', 0xE9, SimdOpKind.maxF32x4),
      ('f32x4.pmin', 0xEA, SimdOpKind.pminF32x4),
      ('f32x4.pmax', 0xEB, SimdOpKind.pmaxF32x4),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
    expect(getSimdOp(0xe8)?.name, 'f32x4.min');
  });

  test(
      'simd_f64x2_abs_min_max_pmin_pmax_have_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('f64x2.abs', 0xEC, SimdOpKind.absF64x2),
      ('f64x2.min', 0xF4, SimdOpKind.minF64x2),
      ('f64x2.max', 0xF5, SimdOpKind.maxF64x2),
      ('f64x2.pmin', 0xF6, SimdOpKind.pminF64x2),
      ('f64x2.pmax', 0xF7, SimdOpKind.pmaxF64x2),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
    expect(getSimdOp(0xed)?.name, 'f64x2.neg');
    expect(getSimdOp(0xf3)?.name, 'f64x2.div');
  });

  test('simd_load_splat_family_has_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('v128.load8_splat', 0x07, SimdOpKind.load8Splat),
      ('v128.load16_splat', 0x08, SimdOpKind.load16Splat),
      ('v128.load32_splat', 0x09, SimdOpKind.load32Splat),
      ('v128.load64_splat', 0x0A, SimdOpKind.load64Splat),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
    expect(getSimdOp(0x00)?.name, 'v128.load');
    expect(getSimdOp(0x0b)?.name, 'v128.store');
  });

  test('simd_load_zero_family_has_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('v128.load32_zero', 0x5C, SimdOpKind.load32Zero),
      ('v128.load64_zero', 0x5D, SimdOpKind.load64Zero),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
    expect(getSimdOp(0x5e)?.name, 'f32x4.demote_f64x2_zero');
  });

  test('simd_load_extend_family_has_the_real_verified_sub_opcode_values', () {
    final rows = <(String, int, SimdOpKind)>[
      ('v128.load8x8_s', 0x01, SimdOpKind.load8x8S),
      ('v128.load8x8_u', 0x02, SimdOpKind.load8x8U),
      ('v128.load16x4_s', 0x03, SimdOpKind.load16x4S),
      ('v128.load16x4_u', 0x04, SimdOpKind.load16x4U),
      ('v128.load32x2_s', 0x05, SimdOpKind.load32x2S),
      ('v128.load32x2_u', 0x06, SimdOpKind.load32x2U),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
    expect(getSimdOp(0x00)?.name, 'v128.load');
    expect(getSimdOp(0x07)?.name, 'v128.load8_splat');
  });

  test(
      'simd_load8_lane_and_store8_lane_have_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('v128.load8_lane', 0x54, SimdOpKind.load8Lane),
      ('v128.store8_lane', 0x58, SimdOpKind.store8Lane),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
    expect(getSimdOp(0x53)?.name, 'v128.any_true');
    expect(getSimdOp(0x5c)?.name, 'v128.load32_zero');
  });

  test(
      'simd_load16_lane_and_store16_lane_have_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('v128.load16_lane', 0x55, SimdOpKind.load16Lane),
      ('v128.store16_lane', 0x59, SimdOpKind.store16Lane),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
    expect(getSimdOp(0x54)?.name, 'v128.load8_lane');
    expect(getSimdOp(0x58)?.name, 'v128.store8_lane');
  });

  test(
      'simd_load32_lane_and_store32_lane_have_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('v128.load32_lane', 0x56, SimdOpKind.load32Lane),
      ('v128.store32_lane', 0x5A, SimdOpKind.store32Lane),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
    expect(getSimdOp(0x55)?.name, 'v128.load16_lane');
    expect(getSimdOp(0x59)?.name, 'v128.store16_lane');
  });

  test(
      'simd_load64_lane_and_store64_lane_have_the_real_verified_sub_opcode_values',
      () {
    final rows = <(String, int, SimdOpKind)>[
      ('v128.load64_lane', 0x57, SimdOpKind.load64Lane),
      ('v128.store64_lane', 0x5B, SimdOpKind.store64Lane),
    ];
    for (final (name, subOpcode, kind) in rows) {
      final op = getSimdOp(subOpcode);
      expect(op, isNotNull, reason: '$subOpcode should be $name');
      expect(op!.name, name);
      expect(op.kind, kind);
      expect(getSimdOpByName(name)?.subOpcode, subOpcode);
    }
    expect(getSimdOp(0x56)?.name, 'v128.load32_lane');
    expect(getSimdOp(0x5a)?.name, 'v128.store32_lane');
    expect(getSimdOp(0x5c)?.name, 'v128.load32_zero');
  });
}
