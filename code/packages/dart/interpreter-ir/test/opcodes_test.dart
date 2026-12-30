/// Mirrors of the reference `opcodes` tests (32 tests).
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:test/test.dart';

void main() {
  group('opcodes', () {
    test('arithmetic ops recognised', () {
      for (final op in ['add', 'sub', 'mul', 'div', 'mod', 'neg']) {
        expect(isArithmetic(op), isTrue, reason: op);
      }
      expect(isArithmetic('jmp'), isFalse);
    });

    test('cmp ops recognised', () {
      for (final op in [
        'cmp_eq',
        'cmp_ne',
        'cmp_lt',
        'cmp_le',
        'cmp_gt',
        'cmp_ge',
      ]) {
        expect(isCmp(op), isTrue, reason: op);
      }
    });

    test('ref type round trip', () {
      expect(isRefType('ref<u8>'), isTrue);
      expect(isRefType('ref<ref<any>>'), isTrue);
      expect(isRefType('u8'), isFalse);
      expect(unwrapRefType('ref<u8>'), equals('u8'));
      expect(unwrapRefType('ref<ref<any>>'), equals('ref<any>'));
      expect(unwrapRefType('u8'), isNull);
      expect(makeRefType('u8'), equals('ref<u8>'));
    });

    test('concrete type check', () {
      for (final t in concreteTypes) {
        expect(isConcreteType(t), isTrue, reason: t);
      }
      expect(isConcreteType('any'), isFalse);
      expect(isConcreteType('polymorphic'), isFalse);
      expect(isConcreteType('ref<u8>'), isTrue);
    });

    test('is known op covers all categories', () {
      for (final op in [
        'const',
        'add',
        'sub',
        'and',
        'cmp_eq',
        'jmp',
        'label',
        'ret',
        'load_reg',
        'call',
        'io_in',
        'cast',
        'alloc',
        'global_load',
        'global_store',
        'alloc_array',
        'array_get',
        'int_to_real',
        'str_const',
        'print_str',
        'alloc_closure',
        'call_closure',
      ]) {
        expect(isKnownOp(op), isTrue, reason: op);
      }
      expect(isKnownOp('tetrad.move'), isFalse);
    });

    test('string ops are classified', () {
      for (final op in [
        'str_const',
        'str_len',
        'str_index',
        'str_concat',
        'str_slice',
        'str_eq',
        'str_cmp',
      ]) {
        expect(isStringOp(op), isTrue, reason: op);
        expect(isValueProducing(op), isTrue, reason: op);
        expect(isKnownOp(op), isTrue, reason: op);
      }
      expect(isStringOp('print_str'), isTrue);
      expect(hasSideEffects('print_str'), isTrue);
      expect(isValueProducing('print_str'), isFalse);
      expect(isAllocating('str_concat'), isTrue);
      expect(isAllocating('str_slice'), isTrue);
      expect(isStrType(strType), isTrue);
      expect(isStrType('array<u8>'), isFalse);
    });

    test('closure type constant', () {
      expect(closureType, equals('closure'));
      expect(isConcreteType(closureType), isFalse);
      expect(closureType, isNot(equals(dynamicType)));
      expect(closureType, isNot(equals(polymorphicType)));
    });

    test('is closure op recognised', () {
      expect(isClosureOp('alloc_closure'), isTrue);
      expect(isClosureOp('call_closure'), isTrue);
      expect(isClosureOp('call_builtin'), isFalse);
      expect(isClosureOp('call'), isFalse);
      expect(isClosureOp('const'), isFalse);
    });

    test('closure ops are known', () {
      expect(isKnownOp('alloc_closure'), isTrue);
      expect(isKnownOp('call_closure'), isTrue);
    });

    test('alloc closure is allocating', () {
      expect(isAllocating('alloc_closure'), isTrue);
      expect(isAllocating('call_closure'), isFalse);
    });

    test('closure ops are value producing', () {
      expect(isValueProducing('alloc_closure'), isTrue);
      expect(isValueProducing('call_closure'), isTrue);
    });

    test('exception type constant', () {
      expect(exceptionType, equals('exception'));
      expect(makeRefType(exceptionType), equals('ref<exception>'));
      expect(isConcreteType(exceptionType), isFalse);
      expect(isConcreteType(makeRefType(exceptionType)), isTrue);
    });

    test('is exception op recognised', () {
      for (final op in ['throw', 'catch', 'landingpad']) {
        expect(isExceptionOp(op), isTrue, reason: '$op exception op');
        expect(isKnownOp(op), isTrue, reason: '$op known op');
      }
      expect(isExceptionOp('jmp'), isFalse);
      expect(isExceptionOp('call'), isFalse);
      expect(isExceptionOp('label'), isFalse);
    });

    test('only landingpad produces a value', () {
      expect(isValueProducing('landingpad'), isTrue);
      expect(isValueProducing('throw'), isFalse);
      expect(isValueProducing('catch'), isFalse);
    });

    test('all three exception ops have side effects', () {
      for (final op in ['throw', 'catch', 'landingpad']) {
        expect(hasSideEffects(op), isTrue, reason: '$op side effects');
      }
    });

    test('exception ops do not allocate themselves', () {
      for (final op in ['throw', 'catch', 'landingpad']) {
        expect(isAllocating(op), isFalse, reason: op);
      }
    });

    test('task ops all recognised', () {
      const taskOps = [
        'task_spawn',
        'task_current',
        'task_yield',
        'task_sleep',
        'task_join',
        'task_cancel',
        'task_check_cancel',
        'task_detach',
      ];
      for (final op in taskOps) {
        expect(isTask(op), isTrue, reason: '$op task op');
        expect(isConcurrency(op), isTrue, reason: '$op concurrency op');
        expect(isKnownOp(op), isTrue, reason: '$op known op');
      }
      expect(isTask('chan_new'), isFalse);
      expect(isTask('group_new'), isFalse);
      expect(isTask('select_new'), isFalse);
      expect(isTask('add'), isFalse);
    });

    test('task group ops all recognised', () {
      const groupOps = [
        'group_new',
        'group_spawn',
        'group_join',
        'group_cancel',
        'group_close',
      ];
      for (final op in groupOps) {
        expect(isTaskGroup(op), isTrue, reason: '$op task-group op');
        expect(isConcurrency(op), isTrue, reason: '$op concurrency op');
      }
      expect(isTaskGroup('task_spawn'), isFalse);
      expect(isTaskGroup('chan_new'), isFalse);
    });

    test('channel ops all recognised', () {
      const chanOps = [
        'chan_new',
        'chan_send',
        'chan_recv',
        'chan_try_send',
        'chan_try_recv',
        'chan_close',
      ];
      for (final op in chanOps) {
        expect(isChannel(op), isTrue, reason: '$op channel op');
        expect(isConcurrency(op), isTrue, reason: '$op concurrency op');
      }
      expect(isChannel('task_spawn'), isFalse);
      expect(isChannel('select_new'), isFalse);
    });

    test('select ops all recognised', () {
      const selOps = [
        'select_new',
        'select_recv',
        'select_send',
        'select_join',
        'select_timer',
        'select_cancel',
        'select_wait',
        'select_default',
      ];
      for (final op in selOps) {
        expect(isSelect(op), isTrue, reason: '$op select op');
        expect(isConcurrency(op), isTrue, reason: '$op concurrency op');
      }
      expect(isSelect('chan_recv'), isFalse);
      expect(isSelect('task_join'), isFalse);
    });

    test('parking ops are a strict subset of concurrency', () {
      const parkingOps = [
        'task_yield',
        'task_sleep',
        'task_join',
        'chan_send',
        'chan_recv',
        'group_join',
        'select_wait',
      ];
      for (final op in parkingOps) {
        expect(isParking(op), isTrue, reason: '$op parking');
        expect(isConcurrency(op), isTrue, reason: '$op concurrency');
      }
      expect(isParking('task_spawn'), isFalse);
      expect(isParking('chan_new'), isFalse);
      expect(isParking('add'), isFalse);
    });

    test('concurrency value producing ops', () {
      const vp = [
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
      ];
      for (final op in vp) {
        expect(isValueProducing(op), isTrue, reason: '$op value-producing');
      }
      for (final op in [
        'task_yield',
        'task_sleep',
        'task_cancel',
        'task_detach',
        'group_join',
        'group_cancel',
        'group_close',
        'chan_send',
        'chan_close',
      ]) {
        expect(
          isValueProducing(op),
          isFalse,
          reason: '$op NOT value-producing',
        );
      }
    });

    test('concurrency side effecting ops', () {
      const se = [
        'task_yield',
        'task_sleep',
        'task_cancel',
        'task_detach',
        'group_join',
        'group_cancel',
        'group_close',
        'chan_send',
        'chan_close',
      ];
      for (final op in se) {
        expect(hasSideEffects(op), isTrue, reason: '$op side effects');
      }
      expect(hasSideEffects('task_spawn'), isFalse);
      expect(hasSideEffects('chan_new'), isFalse);
      expect(hasSideEffects('select_new'), isFalse);
    });

    test('concurrency allocating ops', () {
      const allocOps = [
        'task_spawn',
        'group_new',
        'group_spawn',
        'chan_new',
        'select_new',
      ];
      for (final op in allocOps) {
        expect(isAllocating(op), isTrue, reason: '$op allocating');
      }
      expect(isAllocating('task_yield'), isFalse);
      expect(isAllocating('chan_send'), isFalse);
      expect(isAllocating('select_wait'), isFalse);
    });

    test('task type round trip', () {
      expect(isTaskType('task<void>'), isTrue);
      expect(isTaskType('task<i32>'), isTrue);
      expect(isTaskType('task<any>'), isTrue);
      expect(isTaskType('task_group'), isFalse);
      expect(isTaskType('i32'), isFalse);
      expect(isTaskType('task<'), isFalse);

      expect(makeTaskType('i32'), equals('task<i32>'));
      expect(makeTaskType('void'), equals('task<void>'));

      expect(unwrapTaskType('task<i32>'), equals('i32'));
      expect(unwrapTaskType('task<void>'), equals('void'));
      expect(unwrapTaskType('task<any>'), equals('any'));
      expect(unwrapTaskType('i32'), isNull);
    });

    test('channel type round trip', () {
      expect(isChannelType('channel<i32>'), isTrue);
      expect(isChannelType('channel<any>'), isTrue);
      expect(isChannelType('chan_new'), isFalse);
      expect(isChannelType('i32'), isFalse);

      expect(makeChannelType('i32'), equals('channel<i32>'));
      expect(makeChannelType('u8'), equals('channel<u8>'));

      expect(unwrapChannelType('channel<i32>'), equals('i32'));
      expect(unwrapChannelType('channel<any>'), equals('any'));
      expect(unwrapChannelType('i32'), isNull);
    });

    test('option type round trip', () {
      expect(isOptionType('option<i32>'), isTrue);
      expect(isOptionType('option<any>'), isTrue);
      expect(isOptionType('i32'), isFalse);
      expect(isOptionType('option'), isFalse);

      expect(makeOptionType('i32'), equals('option<i32>'));
      expect(makeOptionType('u8'), equals('option<u8>'));

      expect(unwrapOptionType('option<i32>'), equals('i32'));
      expect(unwrapOptionType('option<any>'), equals('any'));
      expect(unwrapOptionType('i32'), isNull);
    });

    test('is concurrency type covers all variants', () {
      expect(isConcurrencyType('task<i32>'), isTrue);
      expect(isConcurrencyType('task<void>'), isTrue);
      expect(isConcurrencyType('channel<i32>'), isTrue);
      expect(isConcurrencyType('channel<any>'), isTrue);
      expect(isConcurrencyType('option<i32>'), isTrue);
      expect(isConcurrencyType('task_group'), isTrue);
      expect(isConcurrencyType('select_set'), isTrue);
      expect(isConcurrencyType('cancel_token'), isTrue);
      expect(isConcurrencyType('deadline'), isTrue);
      expect(isConcurrencyType('i32'), isFalse);
      expect(isConcurrencyType('ref<u8>'), isFalse);
      expect(isConcurrencyType('any'), isFalse);
      expect(isConcurrencyType('bool'), isFalse);
    });

    test('lang83 ops are known value producing and effectful', () {
      for (final op in [
        'trap',
        'i64_div_floor',
        'i64_mod_floor',
        'f64_sin',
        'f64_pow',
      ]) {
        expect(isKnownOp(op), isTrue, reason: op);
      }
      expect(isKnownOp('print_i64'), isFalse);
      expect(isKnownOp('write_i64'), isFalse);
      expect(isValueProducing('i64_div_floor'), isTrue);
      expect(isValueProducing('i64_mod_floor'), isTrue);
      expect(isValueProducing('f64_sqrt'), isTrue);
      expect(isValueProducing('trap'), isFalse);
      expect(isValueProducing('print_str'), isFalse);
      for (final op in [
        'trap',
        'i64_div_floor',
        'i64_mod_floor',
        'i64_add_ovf',
        'i64_sub_ovf',
        'i64_mul_ovf',
        'i64_neg_ovf',
      ]) {
        expect(hasSideEffects(op), isTrue, reason: '$op survives DCE');
      }
      for (final op in [
        'i64_add_ovf',
        'i64_sub_ovf',
        'i64_mul_ovf',
        'i64_neg_ovf',
      ]) {
        expect(isKnownOp(op), isTrue, reason: op);
        expect(isValueProducing(op), isTrue, reason: op);
        expect(trapKinds(op), equals(['Trap.Overflow']), reason: op);
      }
      expect(hasSideEffects('div'), isFalse);
    });

    test('pr5a trapping string ops have side effects', () {
      for (final entry in [
        ('str_index', 'Trap.Bounds'),
        ('str_slice', 'Trap.Bounds'),
        ('str_concat', 'Trap.Overflow'),
      ]) {
        final (op, kind) = entry;
        expect(hasSideEffects(op), isTrue, reason: '$op survives DCE');
        expect(mayTrap(op), isTrue, reason: op);
        expect(trapKinds(op), equals([kind]), reason: op);
      }
      for (final op in ['str_const', 'str_len', 'str_eq', 'str_cmp']) {
        expect(
          hasSideEffects(op),
          isFalse,
          reason: '$op cannot trap, DCE may drop it',
        );
        expect(mayTrap(op), isFalse, reason: op);
      }
    });

    test('terminators and trap predicates', () {
      for (final op in ['jmp', 'ret', 'ret_void', 'throw', 'trap']) {
        expect(isTerminator(op), isTrue, reason: op);
      }
      for (final op in [
        'jmp_if_true',
        'jmp_if_false',
        'label',
        'call',
        'add',
        'catch',
      ]) {
        expect(isTerminator(op), isFalse, reason: op);
      }
      expect(isTrapOp('trap'), isTrue);
      expect(isTrapOp('throw'), isFalse);
      expect(trapKinds('trap'), equals(['*']));
      expect(trapKinds('unbox'), equals(['Trap.Null']));
      expect(trapKinds('array_set'), equals(['Trap.Bounds']));
      expect(trapKinds('str_slice'), equals(['Trap.Bounds']));
      expect(trapKinds('div'), equals(['Trap.DivZero']));
      expect(trapKinds('print_i64'), isEmpty);
      for (final op in [
        'add',
        'cmp_eq',
        'str_len',
        'jmp',
        'print_str',
        'f64_sin',
      ]) {
        expect(mayTrap(op), isFalse, reason: op);
      }
      for (final op in [
        'trap',
        'div',
        'mod',
        'i64_div_floor',
        'real_to_int_trunc',
        'str_index',
      ]) {
        expect(mayTrap(op), isTrue, reason: op);
      }
    });

    test('is known op includes concurrency', () {
      for (final op in [
        'task_spawn',
        'task_current',
        'task_yield',
        'task_sleep',
        'task_join',
        'task_cancel',
        'task_check_cancel',
        'task_detach',
        'group_new',
        'group_spawn',
        'group_join',
        'group_cancel',
        'group_close',
        'chan_new',
        'chan_send',
        'chan_recv',
        'chan_try_send',
        'chan_try_recv',
        'chan_close',
        'select_new',
        'select_recv',
        'select_send',
        'select_join',
        'select_timer',
        'select_cancel',
        'select_wait',
        'select_default',
      ]) {
        expect(isKnownOp(op), isTrue, reason: '$op in isKnownOp');
      }
    });
  });
}
