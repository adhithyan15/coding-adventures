import 'dart:io';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:coding_adventures_wasm_opcodes/wasm_opcodes.dart';
import 'package:coding_adventures_wasm_types/wasm_types.dart';

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('wasm_opcodes/looks-up-known-opcode-metadata', (_) {
      final opcode = opcodeByCode(0x6c);
      expect(opcode?.mnemonic).toEqual('i32.mul');

      return const Pass();
    })
    ..add('wasm_opcodes/info-value-equality-and-hashing', (_) {
      const a = OpcodeInfo(
          name: 'i32.add',
          opcode: 0x6a,
          category: 'numeric_i32',
          immediates: [],
          stackPop: 2,
          stackPush: 1);
      expect(a == getOpcodeByName('i32.add')).toBeTruthy();
      expect(a.hashCode == getOpcodeByName('i32.add').hashCode).toBeTruthy();
      expect(a == getOpcodeByName('i32.sub')!).toBeFalsy();
      expect(a ==
              const OpcodeInfo(
                  name: 'i32.add',
                  opcode: 0x6a,
                  category: 'numeric_i32',
                  immediates: ['x'],
                  stackPop: 2,
                  stackPush: 1))
          .toBeFalsy();
      expect(a ==
              const OpcodeInfo(
                  name: 'i32.add',
                  opcode: 0x6a,
                  category: 'other',
                  immediates: [],
                  stackPop: 2,
                  stackPush: 1))
          .toBeFalsy();
      expect(a == 'not an opcode').toBeFalsy();
      expect(a.mnemonic).toEqual('i32.add');

      const at = AtomicOpInfo(
          name: 'i32.atomic.load',
          subOpcode: 0x10,
          kind: AtomicOpKind.load,
          valueType: ValueType.i32,
          naturalAlign: 4);
      expect(at == getAtomicOp(0x10)).toBeTruthy();
      expect(at.hashCode == getAtomicOp(0x10).hashCode).toBeTruthy();
      expect(at == getAtomicOp(0x11)!).toBeFalsy();
      expect(at == 'not an op').toBeFalsy();

      const s =
          SimdOpInfo(name: 'i32x4.add', subOpcode: 0xae, kind: SimdOpKind.add);
      expect(s == getSimdOp(0xae)).toBeTruthy();
      expect(s.hashCode == getSimdOp(0xae).hashCode).toBeTruthy();
      expect(s == getSimdOp(0xb1)!).toBeFalsy();
      expect(s == 'not an op').toBeFalsy();

      return const Pass();
    })
    ..add('wasm_opcodes/returns-null-for-unknown-opcodes', (_) {
      expect(opcodeByCode(0xff)).toBeNull();

      return const Pass();
    })
    ..add('wasm_opcodes/test_total_count', (_) {
      expect(wasmOpcodeTable.length).toBeGreaterThanOrEqual(177);

      return const Pass();
    })
    ..add('wasm_opcodes/test_get_opcode_i32_add_by_byte', (_) {
      final info = getOpcode(0x6a);
      expect(info).not.toBeNull();
      expect(info!.name).toEqual('i32.add');

      return const Pass();
    })
    ..add('wasm_opcodes/test_get_opcode_i32_add_by_name', (_) {
      final info = getOpcodeByName('i32.add');
      expect(info).not.toBeNull();
      expect(info!.opcode).toEqual(0x6a);

      return const Pass();
    })
    ..add('wasm_opcodes/test_i32_add_stack_effects', (_) {
      final info = getOpcode(0x6a)!;
      expect(info.stackPop).toEqual(2);
      expect(info.stackPush).toEqual(1);

      return const Pass();
    })
    ..add('wasm_opcodes/test_i32_const_immediates', (_) {
      final info = getOpcode(0x41);
      expect(info).not.toBeNull();
      expect(info!.name).toEqual('i32.const');
      expect(info.immediates).toEqual(['i32']);

      return const Pass();
    })
    ..add('wasm_opcodes/test_i32_load_immediates', (_) {
      final info = getOpcode(0x28);
      expect(info).not.toBeNull();
      expect(info!.name).toEqual('i32.load');
      expect(info.immediates).toEqual(['memarg']);

      return const Pass();
    })
    ..add('wasm_opcodes/test_unknown_byte_returns_none', (_) {
      // 0x06..0x0A are unused in WASM 1.0 (except the two exceptions
      // opcodes at 0x08/0x0A, which 0x06 is not).
      expect(getOpcode(0x06)).toBeNull();
      expect(getOpcode(0xff)).toBeNull();

      return const Pass();
    })
    ..add('wasm_opcodes/test_unknown_name_returns_none', (_) {
      expect(getOpcodeByName('i32.banana')).toBeNull();
      expect(getOpcodeByName('')).toBeNull();

      return const Pass();
    })
    ..add('wasm_opcodes/test_all_bytes_unique', (_) {
      final seen = <int>{};
      for (final op in wasmOpcodeTable) {
        expect(seen.add(op.opcode)).toBeTruthy();
      }

      return const Pass();
    })
    ..add('wasm_opcodes/test_all_names_unique', (_) {
      final seen = <String>{};
      for (final op in wasmOpcodeTable) {
        expect(seen.add(op.name)).toBeTruthy();
      }

      return const Pass();
    })
    ..add('wasm_opcodes/test_count_consistency', (_) {
      var nameCount = 0;
      for (final op in wasmOpcodeTable) {
        if (getOpcodeByName(op.name) != null) nameCount++;
      }
      expect(nameCount == wasmOpcodeTable.length).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_opcodes/test_categories', (_) {
      expect(getOpcode(0x00)!.category).toEqual('control');
      expect(getOpcode(0x1a)!.category).toEqual('parametric');
      expect(getOpcode(0x20)!.category).toEqual('variable');
      expect(getOpcode(0x28)!.category).toEqual('memory');
      expect(getOpcode(0x41)!.category).toEqual('numeric_i32');
      expect(getOpcode(0x42)!.category).toEqual('numeric_i64');
      expect(getOpcode(0x43)!.category).toEqual('numeric_f32');
      expect(getOpcode(0x44)!.category).toEqual('numeric_f64');
      expect(getOpcode(0xa7)!.category).toEqual('conversion');

      return const Pass();
    })
    ..add('wasm_opcodes/test_call_indirect_immediates', (_) {
      final info = getOpcode(0x11)!;
      expect(info.name).toEqual('call_indirect');
      expect(info.immediates).toEqual(['typeidx', 'tableidx']);
      expect(info.stackPop).toEqual(1);

      return const Pass();
    })
    ..add('wasm_opcodes/test_select_stack', (_) {
      final info = getOpcodeByName('select')!;
      expect(info.stackPop).toEqual(3);
      expect(info.stackPush).toEqual(1);

      return const Pass();
    })
    ..add('wasm_opcodes/test_memory_grow_stack', (_) {
      final info = getOpcode(0x40)!;
      expect(info.name).toEqual('memory.grow');
      expect(info.stackPop).toEqual(1);
      expect(info.stackPush).toEqual(1);

      return const Pass();
    })
    ..add('wasm_opcodes/test_conversions_stack_effects', (_) {
      for (final op
          in wasmOpcodeTable.where((o) => o.category == 'conversion')) {
        expect(op.stackPop).toEqual(1);
        expect(op.stackPush).toEqual(1);
        expect(op.immediates).toHaveLength(0);
      }

      return const Pass();
    })
    ..add('wasm_opcodes/test_f64_reinterpret_i64', (_) {
      final info = getOpcode(0xbf);
      expect(info).not.toBeNull();
      expect(info!.name).toEqual('f64.reinterpret_i64');

      return const Pass();
    })
    ..add('wasm_opcodes/test_sign_extension_opcodes', (_) {
      final expected = [
        (0xc0, 'i32.extend8_s'),
        (0xc1, 'i32.extend16_s'),
        (0xc2, 'i64.extend8_s'),
        (0xc3, 'i64.extend16_s'),
        (0xc4, 'i64.extend32_s'),
      ];
      for (final (byte, name) in expected) {
        final byByte = getOpcode(byte);
        expect(byByte).not.toBeNull();
        expect(byByte!.name == name).toBeTruthy();
        final byName = getOpcodeByName(name);
        expect(byName).not.toBeNull();
        expect(byName!.opcode == byte).toBeTruthy();
      }

      return const Pass();
    })
    ..add('wasm_opcodes/test_reference_types_opcodes', (_) {
      final tableGet = getOpcode(0x25);
      expect(tableGet).not.toBeNull();
      expect(tableGet!.name).toEqual('table.get');
      expect(tableGet.immediates).toEqual(['tableidx']);
      expect(tableGet.stackPop).toEqual(1);
      expect(tableGet.stackPush).toEqual(1);

      final tableSet = getOpcode(0x26);
      expect(tableSet).not.toBeNull();
      expect(tableSet!.name).toEqual('table.set');
      expect(tableSet.immediates).toEqual(['tableidx']);
      expect(tableSet.stackPop).toEqual(2);
      expect(tableSet.stackPush).toEqual(0);

      final refFunc = getOpcode(0xd2);
      expect(refFunc).not.toBeNull();
      expect(refFunc!.name).toEqual('ref.func');
      expect(refFunc.immediates).toEqual(['funcidx']);
      expect(refFunc.stackPop).toEqual(0);
      expect(refFunc.stackPush).toEqual(1);

      expect(getOpcodeByName('table.get')?.opcode).toEqual(0x25);
      expect(getOpcodeByName('table.set')?.opcode).toEqual(0x26);
      expect(getOpcodeByName('ref.func')?.opcode).toEqual(0xd2);

      expect(getOpcode(0xd0)).toBeNull();
      expect(getOpcode(0xd1)).toBeNull();

      return const Pass();
    })
    ..add('wasm_opcodes/test_tail_call_opcodes', (_) {
      final returnCall = getOpcode(0x12);
      expect(returnCall).not.toBeNull();
      expect(returnCall!.name).toEqual('return_call');
      expect(returnCall.immediates).toEqual(['funcidx']);

      final returnCallIndirect = getOpcode(0x13);
      expect(returnCallIndirect).not.toBeNull();
      expect(returnCallIndirect!.name).toEqual('return_call_indirect');
      expect(returnCallIndirect.immediates).toEqual(['typeidx', 'tableidx']);

      expect(getOpcodeByName('return_call')?.opcode).toEqual(0x12);
      expect(getOpcodeByName('return_call_indirect')?.opcode).toEqual(0x13);

      return const Pass();
    })
    ..add(
        'wasm_opcodes/atomic_ops_table_has_the_expected_count_and_no_duplicates',
        (_) {
      // notify + wait32 + wait64 + fence + 7 loads + 7 stores + (6 RMW
      // op kinds + cmpxchg = 7 op kinds) * 7 width variants each =
      // 3 + 1 + 7 + 7 + 49 = 67.
      expect(wasmAtomicTable.length == 3 + 1 + 7 + 7 + 7 * 7).toBeTruthy();

      final seenBytes = <int>{};
      final seenNames = <String>{};
      for (final op in wasmAtomicTable) {
        expect(seenBytes.add(op.subOpcode)).toBeTruthy();
        expect(seenNames.add(op.name)).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/atomic_ops_byte_range_is_contiguous_and_matches_the_spec',
        (_) {
      // notify/wait32/wait64/fence at 0x00-0x03, loads+stores
      // 0x10-0x1D, RMW+cmpxchg 0x1E-0x4E.
      for (var byte = 0x00; byte <= 0x03; byte++) {
        expect(getAtomicOp(byte)).not.toBeNull();
      }
      for (var byte = 0x10; byte <= 0x4e; byte++) {
        expect(getAtomicOp(byte)).not.toBeNull();
      }
      for (var byte = 0x04; byte <= 0x0f; byte++) {
        expect(getAtomicOp(byte)).toBeNull();
      }

      return const Pass();
    })
    ..add('wasm_opcodes/atomic_ops_spot_check_loads_stores_rmw_cmpxchg', (_) {
      final load = getAtomicOp(0x10);
      expect(load).not.toBeNull();
      expect(load!.name).toEqual('i32.atomic.load');
      expect(load.kind == AtomicOpKind.load).toBeTruthy();
      expect(load.valueType == ValueType.i32).toBeTruthy();
      expect(load.naturalAlign).toEqual(4);

      final store8 = getAtomicOp(0x1b);
      expect(store8).not.toBeNull();
      expect(store8!.name).toEqual('i64.atomic.store8');
      expect(store8.kind == AtomicOpKind.store).toBeTruthy();
      expect(store8.valueType == ValueType.i64).toBeTruthy();
      expect(store8.naturalAlign).toEqual(1);

      final rmwAdd = getAtomicOp(0x1e);
      expect(rmwAdd).not.toBeNull();
      expect(rmwAdd!.name).toEqual('i32.atomic.rmw.add');
      expect(rmwAdd.kind == AtomicOpKind.rmw).toBeTruthy();

      final cmpxchg = getAtomicOp(0x4e);
      expect(cmpxchg).not.toBeNull();
      expect(cmpxchg!.name).toEqual('i64.atomic.rmw32.cmpxchg_u');
      expect(cmpxchg.kind == AtomicOpKind.cmpxchg).toBeTruthy();
      expect(cmpxchg.valueType == ValueType.i64).toBeTruthy();
      expect(cmpxchg.naturalAlign).toEqual(4);

      final fence = getAtomicOp(0x03);
      expect(fence).not.toBeNull();
      expect(fence!.kind == AtomicOpKind.fence).toBeTruthy();
      expect(fence.valueType).toBeNull();

      expect(getAtomicOpByName('i32.atomic.load')?.subOpcode).toEqual(0x10);
      expect(getAtomicOpByName('i64.atomic.rmw32.cmpxchg_u')?.subOpcode)
          .toEqual(0x4e);

      return const Pass();
    })
    ..add(
        'wasm_opcodes/atomic_ops_notify_and_wait_are_present_with_correct_shapes',
        (_) {
      final notify = getAtomicOp(0x00);
      expect(notify).not.toBeNull();
      expect(notify!.name).toEqual('memory.atomic.notify');
      expect(notify.kind == AtomicOpKind.notify).toBeTruthy();
      expect(notify.valueType).toBeNull();

      final wait32 = getAtomicOp(0x01);
      expect(wait32).not.toBeNull();
      expect(wait32!.name).toEqual('memory.atomic.wait32');
      expect(wait32.kind == AtomicOpKind.wait).toBeTruthy();
      expect(wait32.valueType == ValueType.i32).toBeTruthy();

      final wait64 = getAtomicOp(0x02);
      expect(wait64).not.toBeNull();
      expect(wait64!.name).toEqual('memory.atomic.wait64');
      expect(wait64.kind == AtomicOpKind.wait).toBeTruthy();
      expect(wait64.valueType == ValueType.i64).toBeTruthy();

      expect(getAtomicOpByName('memory.atomic.notify')?.subOpcode)
          .toEqual(0x00);

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_ops_table_has_the_expected_250_entries_and_no_duplicates',
        (_) {
      expect(wasmSimdTable.length).toEqual(252);

      final seenSubOpcodes = <int>{};
      final seenNames = <String>{};
      for (final op in wasmSimdTable) {
        expect(seenSubOpcodes.add(op.subOpcode)).toBeTruthy();
        expect(seenNames.add(op.name)).toBeTruthy();
      }

      return const Pass();
    })
    ..add('wasm_opcodes/simd_ops_have_the_real_verified_sub_opcode_values',
        (_) {
      final v128Const = getSimdOp(0x0c);
      expect(v128Const).not.toBeNull();
      expect(v128Const!.name).toEqual('v128.const');
      expect(v128Const.kind == SimdOpKind.v128Const).toBeTruthy();

      final splat = getSimdOp(0x11);
      expect(splat).not.toBeNull();
      expect(splat!.name).toEqual('i32x4.splat');
      expect(splat.kind == SimdOpKind.splat).toBeTruthy();

      final eq = getSimdOp(0x37);
      expect(eq).not.toBeNull();
      expect(eq!.name).toEqual('i32x4.eq');
      expect(eq.kind == SimdOpKind.eq).toBeTruthy();

      final extractLane = getSimdOp(0x1b);
      expect(extractLane).not.toBeNull();
      expect(extractLane!.name).toEqual('i32x4.extract_lane');
      expect(extractLane.kind == SimdOpKind.extractLane).toBeTruthy();

      // i32x4.add's real sub-opcode is 174 (0xAE) — deliberately >= 128.
      final add = getSimdOp(174);
      expect(add).not.toBeNull();
      expect(add!.name).toEqual('i32x4.add');
      expect(add.kind == SimdOpKind.add).toBeTruthy();
      expect(add.subOpcode).toEqual(0xae);

      expect(getSimdOpByName('i32x4.add')?.subOpcode).toEqual(174);

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_rounding_family_has_the_real_verified_sub_opcode_values',
        (_) {
      SimdOpInfo check(int sub, String name, SimdOpKind kind) {
        final op = getSimdOp(sub);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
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
      expect(nearest.subOpcode).toEqual(0x94);

      expect(getSimdOpByName('f64x2.nearest')?.subOpcode).toEqual(148);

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
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
      }

      return const Pass();
    })
    ..add('wasm_opcodes/simd_op_unknown_sub_opcode_returns_none', (_) {
      expect(getSimdOp(0xffff)).toBeNull();
      expect(getSimdOpByName('i8x16.definitely_not_a_real_simd_op')).toBeNull();

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_i8x16_shuffle_has_the_real_verified_sub_opcode_value',
        (_) {
      final op = getSimdOp(0x0d);
      expect(op).not.toBeNull();
      expect(op!.name).toEqual('i8x16.shuffle');
      expect(op.kind == SimdOpKind.shuffle).toBeTruthy();
      expect(getSimdOpByName('i8x16.shuffle')?.subOpcode).toEqual(0x0d);

      expect(getSimdOp(0x0c)?.name).toEqual('v128.const');
      expect(getSimdOp(0x0e)?.name).toEqual('i8x16.swizzle');

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_i16x8_q15mulr_sat_s_has_the_real_verified_sub_opcode_value',
        (_) {
      final op = getSimdOp(0x82);
      expect(op).not.toBeNull();
      expect(op!.name).toEqual('i16x8.q15mulr_sat_s');
      expect(op.kind == SimdOpKind.q15mulrSatI16x8S).toBeTruthy();
      expect(getSimdOpByName('i16x8.q15mulr_sat_s')?.subOpcode).toEqual(0x82);

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_relaxed_swizzle_has_the_real_verified_sub_opcode_value',
        (_) {
      final op = getSimdOp(0x100);
      expect(op).not.toBeNull();
      expect(op!.name).toEqual('i8x16.relaxed_swizzle');
      expect(op.kind == SimdOpKind.relaxedSwizzle).toBeTruthy();
      expect(getSimdOpByName('i8x16.relaxed_swizzle')?.subOpcode)
          .toEqual(0x100);

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_relaxed_q15mulr_s_has_the_real_verified_sub_opcode_value',
        (_) {
      final op = getSimdOp(0x111);
      expect(op).not.toBeNull();
      expect(op!.name).toEqual('i16x8.relaxed_q15mulr_s');
      expect(op.kind == SimdOpKind.relaxedQ15mulrI16x8S).toBeTruthy();
      expect(getSimdOpByName('i16x8.relaxed_q15mulr_s')?.subOpcode)
          .toEqual(0x111);

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_relaxed_min_max_have_the_real_verified_sub_opcode_values',
        (_) {
      final min32 = getSimdOp(0x10d);
      expect(min32).not.toBeNull();
      expect(min32!.name).toEqual('f32x4.relaxed_min');
      expect(min32.kind == SimdOpKind.relaxedMinF32x4).toBeTruthy();
      expect(getSimdOpByName('f32x4.relaxed_min')?.subOpcode).toEqual(0x10d);

      final max32 = getSimdOp(0x10e);
      expect(max32).not.toBeNull();
      expect(max32!.name).toEqual('f32x4.relaxed_max');
      expect(max32.kind == SimdOpKind.relaxedMaxF32x4).toBeTruthy();
      expect(getSimdOpByName('f32x4.relaxed_max')?.subOpcode).toEqual(0x10e);

      final min64 = getSimdOp(0x10f);
      expect(min64).not.toBeNull();
      expect(min64!.name).toEqual('f64x2.relaxed_min');
      expect(min64.kind == SimdOpKind.relaxedMinF64x2).toBeTruthy();
      expect(getSimdOpByName('f64x2.relaxed_min')?.subOpcode).toEqual(0x10f);

      final max64 = getSimdOp(0x110);
      expect(max64).not.toBeNull();
      expect(max64!.name).toEqual('f64x2.relaxed_max');
      expect(max64.kind == SimdOpKind.relaxedMaxF64x2).toBeTruthy();
      expect(getSimdOpByName('f64x2.relaxed_max')?.subOpcode).toEqual(0x110);

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_relaxed_laneselect_has_the_real_verified_sub_opcode_values',
        (_) {
      final i8 = getSimdOp(0x109);
      expect(i8).not.toBeNull();
      expect(i8!.name).toEqual('i8x16.relaxed_laneselect');
      expect(i8.kind == SimdOpKind.relaxedLaneselectI8x16).toBeTruthy();
      expect(getSimdOpByName('i8x16.relaxed_laneselect')?.subOpcode)
          .toEqual(0x109);

      final i16 = getSimdOp(0x10a);
      expect(i16).not.toBeNull();
      expect(i16!.name).toEqual('i16x8.relaxed_laneselect');
      expect(i16.kind == SimdOpKind.relaxedLaneselectI16x8).toBeTruthy();
      expect(getSimdOpByName('i16x8.relaxed_laneselect')?.subOpcode)
          .toEqual(0x10a);

      final i32 = getSimdOp(0x10b);
      expect(i32).not.toBeNull();
      expect(i32!.name).toEqual('i32x4.relaxed_laneselect');
      expect(i32.kind == SimdOpKind.relaxedLaneselectI32x4).toBeTruthy();
      expect(getSimdOpByName('i32x4.relaxed_laneselect')?.subOpcode)
          .toEqual(0x10b);

      final i64 = getSimdOp(0x10c);
      expect(i64).not.toBeNull();
      expect(i64!.name).toEqual('i64x2.relaxed_laneselect');
      expect(i64.kind == SimdOpKind.relaxedLaneselectI64x2).toBeTruthy();
      expect(getSimdOpByName('i64x2.relaxed_laneselect')?.subOpcode)
          .toEqual(0x10c);

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_relaxed_madd_nmadd_have_the_real_verified_sub_opcode_values',
        (_) {
      final madd32 = getSimdOp(0x105);
      expect(madd32).not.toBeNull();
      expect(madd32!.name).toEqual('f32x4.relaxed_madd');
      expect(madd32.kind == SimdOpKind.relaxedMaddF32x4).toBeTruthy();
      expect(getSimdOpByName('f32x4.relaxed_madd')?.subOpcode).toEqual(0x105);

      final nmadd32 = getSimdOp(0x106);
      expect(nmadd32).not.toBeNull();
      expect(nmadd32!.name).toEqual('f32x4.relaxed_nmadd');
      expect(nmadd32.kind == SimdOpKind.relaxedNmaddF32x4).toBeTruthy();
      expect(getSimdOpByName('f32x4.relaxed_nmadd')?.subOpcode).toEqual(0x106);

      final madd64 = getSimdOp(0x107);
      expect(madd64).not.toBeNull();
      expect(madd64!.name).toEqual('f64x2.relaxed_madd');
      expect(madd64.kind == SimdOpKind.relaxedMaddF64x2).toBeTruthy();
      expect(getSimdOpByName('f64x2.relaxed_madd')?.subOpcode).toEqual(0x107);

      final nmadd64 = getSimdOp(0x108);
      expect(nmadd64).not.toBeNull();
      expect(nmadd64!.name).toEqual('f64x2.relaxed_nmadd');
      expect(nmadd64.kind == SimdOpKind.relaxedNmaddF64x2).toBeTruthy();
      expect(getSimdOpByName('f64x2.relaxed_nmadd')?.subOpcode).toEqual(0x108);

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_relaxed_dot_product_has_the_real_verified_sub_opcode_values',
        (_) {
      final dot16 = getSimdOp(0x112);
      expect(dot16).not.toBeNull();
      expect(dot16!.name).toEqual('i16x8.relaxed_dot_i8x16_i7x16_s');
      expect(dot16.kind == SimdOpKind.relaxedDotI8x16I7x16S).toBeTruthy();
      expect(getSimdOpByName('i16x8.relaxed_dot_i8x16_i7x16_s')?.subOpcode)
          .toEqual(0x112);

      final dot32add = getSimdOp(0x113);
      expect(dot32add).not.toBeNull();
      expect(dot32add!.name).toEqual('i32x4.relaxed_dot_i8x16_i7x16_add_s');
      expect(dot32add.kind == SimdOpKind.relaxedDotI8x16I7x16AddS).toBeTruthy();
      expect(getSimdOpByName('i32x4.relaxed_dot_i8x16_i7x16_add_s')?.subOpcode)
          .toEqual(0x113);

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_i32x4_arith_and_cmp_widening_has_the_real_verified_sub_opcode_values',
        (_) {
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
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_i32x4_arith2_widening_has_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('i32x4.abs', 0xA0, SimdOpKind.abs),
        ('i32x4.min_s', 0xB6, SimdOpKind.minS),
        ('i32x4.min_u', 0xB7, SimdOpKind.minU),
        ('i32x4.max_s', 0xB8, SimdOpKind.maxS),
        ('i32x4.max_u', 0xB9, SimdOpKind.maxU),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_i32x4_from_i16x8_widening_has_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        (
          'i32x4.extadd_pairwise_i16x8_s',
          0x7E,
          SimdOpKind.extaddPairwiseI16x8S
        ),
        (
          'i32x4.extadd_pairwise_i16x8_u',
          0x7F,
          SimdOpKind.extaddPairwiseI16x8U
        ),
        ('i32x4.dot_i16x8_s', 0xBA, SimdOpKind.dotI16x8S),
        ('i32x4.extmul_low_i16x8_s', 0xBC, SimdOpKind.extmulLowI16x8S),
        ('i32x4.extmul_high_i16x8_s', 0xBD, SimdOpKind.extmulHighI16x8S),
        ('i32x4.extmul_low_i16x8_u', 0xBE, SimdOpKind.extmulLowI16x8U),
        ('i32x4.extmul_high_i16x8_u', 0xBF, SimdOpKind.extmulHighI16x8U),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_i8x16_first_slice_has_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('i8x16.neg', 0x61, SimdOpKind.negI8x16),
        ('i8x16.add', 0x6E, SimdOpKind.addI8x16),
        ('i8x16.sub', 0x71, SimdOpKind.subI8x16),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }
      expect(getSimdOpByName('i8x16.mul')).toBeNull();

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_i16x8_first_slice_has_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('i16x8.neg', 0x81, SimdOpKind.negI16x8),
        ('i16x8.add', 0x8E, SimdOpKind.addI16x8),
        ('i16x8.sub', 0x91, SimdOpKind.subI16x8),
        ('i16x8.mul', 0x95, SimdOpKind.mulI16x8),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_i16x8_cmp_family_has_the_real_verified_sub_opcode_values',
        (_) {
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
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_i8x16_cmp_family_has_the_real_verified_sub_opcode_values',
        (_) {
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
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_i8x16_arith2_family_has_the_real_verified_sub_opcode_values',
        (_) {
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
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_i16x8_arith2_family_has_the_real_verified_sub_opcode_values',
        (_) {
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
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_i16x8_from_i8x16_widening_family_has_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        (
          'i16x8.extadd_pairwise_i8x16_s',
          0x7C,
          SimdOpKind.extaddPairwiseI8x16S
        ),
        (
          'i16x8.extadd_pairwise_i8x16_u',
          0x7D,
          SimdOpKind.extaddPairwiseI8x16U
        ),
        ('i16x8.extmul_low_i8x16_s', 0x9C, SimdOpKind.extmulLowI8x16S),
        ('i16x8.extmul_high_i8x16_s', 0x9D, SimdOpKind.extmulHighI8x16S),
        ('i16x8.extmul_low_i8x16_u', 0x9E, SimdOpKind.extmulLowI8x16U),
        ('i16x8.extmul_high_i8x16_u', 0x9F, SimdOpKind.extmulHighI8x16U),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_bitwise_family_has_the_real_verified_sub_opcode_values',
        (_) {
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
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_boolean_reduction_and_bitmask_family_has_the_real_verified_sub_opcode_values',
        (_) {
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
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_i64x2_arith_and_cmp_family_has_the_real_verified_sub_opcode_values',
        (_) {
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
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_shift_family_has_the_real_verified_sub_opcode_values',
        (_) {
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
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_load_and_store_have_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('v128.load', 0x00, SimdOpKind.load),
        ('v128.store', 0x0B, SimdOpKind.store),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_splat_family_has_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('i8x16.splat', 0x0F, SimdOpKind.splatI8x16),
        ('i16x8.splat', 0x10, SimdOpKind.splatI16x8),
        ('i64x2.splat', 0x12, SimdOpKind.splatI64x2),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_float_splat_family_has_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('f32x4.splat', 0x13, SimdOpKind.splatF32x4),
        ('f64x2.splat', 0x14, SimdOpKind.splatF64x2),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_i8x16_swizzle_and_lane_family_has_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('i8x16.swizzle', 0x0E, SimdOpKind.swizzle),
        ('i8x16.extract_lane_s', 0x15, SimdOpKind.extractLaneI8x16S),
        ('i8x16.extract_lane_u', 0x16, SimdOpKind.extractLaneI8x16U),
        ('i8x16.replace_lane', 0x17, SimdOpKind.replaceLaneI8x16),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_extract_replace_lane_family_pr37_has_the_real_verified_sub_opcode_values',
        (_) {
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
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_f32x4_arith3_family_has_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('f32x4.abs', 0xE0, SimdOpKind.absF32x4),
        ('f32x4.mul', 0xE6, SimdOpKind.mulF32x4),
        ('f32x4.min', 0xE8, SimdOpKind.minF32x4),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_f32x4_arith_family_has_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('f32x4.neg', 0xE1, SimdOpKind.negF32x4),
        ('f32x4.sqrt', 0xE3, SimdOpKind.sqrtF32x4),
        ('f32x4.add', 0xE4, SimdOpKind.addF32x4),
        ('f32x4.sub', 0xE5, SimdOpKind.subF32x4),
        ('f32x4.div', 0xE7, SimdOpKind.divF32x4),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_f32x4_cmp_family_has_the_real_verified_sub_opcode_values',
        (_) {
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
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_i32x4_f32x4_conversion_family_has_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('i32x4.trunc_sat_f32x4_s', 0xF8, SimdOpKind.truncSatF32x4S),
        ('i32x4.trunc_sat_f32x4_u', 0xF9, SimdOpKind.truncSatF32x4U),
        ('f32x4.convert_i32x4_s', 0xFA, SimdOpKind.convertI32x4S),
        ('f32x4.convert_i32x4_u', 0xFB, SimdOpKind.convertI32x4U),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_i64x2_from_i32x4_widening_family_has_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('i64x2.extmul_low_i32x4_s', 0xDC, SimdOpKind.extmulLowI64x2S),
        ('i64x2.extmul_high_i32x4_s', 0xDD, SimdOpKind.extmulHighI64x2S),
        ('i64x2.extmul_low_i32x4_u', 0xDE, SimdOpKind.extmulLowI64x2U),
        ('i64x2.extmul_high_i32x4_u', 0xDF, SimdOpKind.extmulHighI64x2U),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }
      expect(getSimdOpByName('i64x2.dot_i32x4_s')).toBeNull();

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_i32x4_trunc_sat_f64x2_zero_family_has_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('i32x4.trunc_sat_f64x2_s_zero', 0xFC, SimdOpKind.truncSatF64x2SZero),
        ('i32x4.trunc_sat_f64x2_u_zero', 0xFD, SimdOpKind.truncSatF64x2UZero),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_extend_low_high_widening_family_has_the_real_verified_sub_opcode_values',
        (_) {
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
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_i64x2_extend_low_high_widening_family_has_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('i64x2.extend_low_i32x4_s', 0xC7, SimdOpKind.extendLowI32x4S),
        ('i64x2.extend_high_i32x4_s', 0xC8, SimdOpKind.extendHighI32x4S),
        ('i64x2.extend_low_i32x4_u', 0xC9, SimdOpKind.extendLowI32x4U),
        ('i64x2.extend_high_i32x4_u', 0xCA, SimdOpKind.extendHighI32x4U),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_narrow_saturating_family_has_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('i8x16.narrow_i16x8_s', 0x65, SimdOpKind.narrowI16x8S),
        ('i8x16.narrow_i16x8_u', 0x66, SimdOpKind.narrowI16x8U),
        ('i16x8.narrow_i32x4_s', 0x85, SimdOpKind.narrowI32x4S),
        ('i16x8.narrow_i32x4_u', 0x86, SimdOpKind.narrowI32x4U),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_promote_demote_convert_low_family_has_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('f32x4.demote_f64x2_zero', 0x5E, SimdOpKind.demoteF64x2Zero),
        ('f64x2.promote_low_f32x4', 0x5F, SimdOpKind.promoteLowF32x4),
        ('f64x2.convert_low_i32x4_s', 0xFE, SimdOpKind.convertLowI32x4S),
        ('f64x2.convert_low_i32x4_u', 0xFF, SimdOpKind.convertLowI32x4U),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_f64x2_arith_family_has_the_real_verified_sub_opcode_values',
        (_) {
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
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }
      expect(getSimdOp(0xee)).toBeNull();

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_f64x2_cmp_family_has_the_real_verified_sub_opcode_values',
        (_) {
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
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }
      for (var sub = 0x41; sub <= 0x46; sub++) {
        final op = getSimdOp(sub)!;
        expect(op.name.startsWith('f32x4.')).toBeTruthy();
      }
      expect(getSimdOp(0x4d)?.name).toEqual('v128.not');

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_sat_add_sub_family_has_the_real_verified_sub_opcode_values',
        (_) {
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
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }
      expect(getSimdOp(0x6e)?.name).toEqual('i8x16.add');
      expect(getSimdOp(0x71)?.name).toEqual('i8x16.sub');
      expect(getSimdOp(0x8e)?.name).toEqual('i16x8.add');
      expect(getSimdOp(0x91)?.name).toEqual('i16x8.sub');

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_f32x4_max_pmin_pmax_have_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('f32x4.max', 0xE9, SimdOpKind.maxF32x4),
        ('f32x4.pmin', 0xEA, SimdOpKind.pminF32x4),
        ('f32x4.pmax', 0xEB, SimdOpKind.pmaxF32x4),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }
      expect(getSimdOp(0xe8)?.name).toEqual('f32x4.min');

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_f64x2_abs_min_max_pmin_pmax_have_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('f64x2.abs', 0xEC, SimdOpKind.absF64x2),
        ('f64x2.min', 0xF4, SimdOpKind.minF64x2),
        ('f64x2.max', 0xF5, SimdOpKind.maxF64x2),
        ('f64x2.pmin', 0xF6, SimdOpKind.pminF64x2),
        ('f64x2.pmax', 0xF7, SimdOpKind.pmaxF64x2),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }
      expect(getSimdOp(0xed)?.name).toEqual('f64x2.neg');
      expect(getSimdOp(0xf3)?.name).toEqual('f64x2.div');

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_load_splat_family_has_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('v128.load8_splat', 0x07, SimdOpKind.load8Splat),
        ('v128.load16_splat', 0x08, SimdOpKind.load16Splat),
        ('v128.load32_splat', 0x09, SimdOpKind.load32Splat),
        ('v128.load64_splat', 0x0A, SimdOpKind.load64Splat),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }
      expect(getSimdOp(0x00)?.name).toEqual('v128.load');
      expect(getSimdOp(0x0b)?.name).toEqual('v128.store');

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_load_zero_family_has_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('v128.load32_zero', 0x5C, SimdOpKind.load32Zero),
        ('v128.load64_zero', 0x5D, SimdOpKind.load64Zero),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }
      expect(getSimdOp(0x5e)?.name).toEqual('f32x4.demote_f64x2_zero');

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_load_extend_family_has_the_real_verified_sub_opcode_values',
        (_) {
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
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }
      expect(getSimdOp(0x00)?.name).toEqual('v128.load');
      expect(getSimdOp(0x07)?.name).toEqual('v128.load8_splat');

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_load8_lane_and_store8_lane_have_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('v128.load8_lane', 0x54, SimdOpKind.load8Lane),
        ('v128.store8_lane', 0x58, SimdOpKind.store8Lane),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }
      expect(getSimdOp(0x53)?.name).toEqual('v128.any_true');
      expect(getSimdOp(0x5c)?.name).toEqual('v128.load32_zero');

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_load16_lane_and_store16_lane_have_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('v128.load16_lane', 0x55, SimdOpKind.load16Lane),
        ('v128.store16_lane', 0x59, SimdOpKind.store16Lane),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }
      expect(getSimdOp(0x54)?.name).toEqual('v128.load8_lane');
      expect(getSimdOp(0x58)?.name).toEqual('v128.store8_lane');

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_load32_lane_and_store32_lane_have_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('v128.load32_lane', 0x56, SimdOpKind.load32Lane),
        ('v128.store32_lane', 0x5A, SimdOpKind.store32Lane),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }
      expect(getSimdOp(0x55)?.name).toEqual('v128.load16_lane');
      expect(getSimdOp(0x59)?.name).toEqual('v128.store16_lane');

      return const Pass();
    })
    ..add(
        'wasm_opcodes/simd_load64_lane_and_store64_lane_have_the_real_verified_sub_opcode_values',
        (_) {
      final rows = <(String, int, SimdOpKind)>[
        ('v128.load64_lane', 0x57, SimdOpKind.load64Lane),
        ('v128.store64_lane', 0x5B, SimdOpKind.store64Lane),
      ];
      for (final (name, subOpcode, kind) in rows) {
        final op = getSimdOp(subOpcode);
        expect(op).not.toBeNull();
        expect(op!.name == name).toBeTruthy();
        expect(op.kind == kind).toBeTruthy();
        expect(getSimdOpByName(name)?.subOpcode == subOpcode).toBeTruthy();
      }
      expect(getSimdOp(0x56)?.name).toEqual('v128.load32_lane');
      expect(getSimdOp(0x5a)?.name).toEqual('v128.store32_lane');
      expect(getSimdOp(0x5c)?.name).toEqual('v128.load32_zero');

      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
