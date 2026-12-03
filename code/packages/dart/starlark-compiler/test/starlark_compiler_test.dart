import 'dart:io';
import 'dart:math';

import 'package:coding_adventures_starlark_compiler/starlark_compiler.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

void registerStarlarkCompilerTests(Suite suite) {
  suite
    ..add('opcode_enumeration/defines-exactly-61-opcodes', (_) {
      expect(Op.values.length).toBe(61);
      expect(expectedOpcodeCount).toBe(61);
      return const Pass();
    })
    ..add('opcode_enumeration/valid-8-bit-unsigned-byte-values', (_) {
      for (final op in Op.values) {
        expect(op.byteValue >= 0x01 && op.byteValue <= 0xFF).toBeTruthy();
        expect(opByte(op)).toBe(op.byteValue);
        expect(op.symbol.isNotEmpty).toBeTruthy();
        expect(opSymbol(op)).toBe(op.symbol);
        expect(op.toString()).toBe(op.symbol);
      }
      return const Pass();
    })
    ..add('opcode_enumeration/matches-category-high-nibbles', (_) {
      for (final op in Op.values) {
        final expectedNibble = (op.byteValue >> 4) & 0x0F;
        expect(op.category.nibble).toBe(expectedNibble);
        expect(opCategory(op)).toBe(op.category);
      }
      return const Pass();
    })
    ..add('op_category/defines-exactly-12-categories', (_) {
      expect(OpCategory.values.length).toBe(12);
      return const Pass();
    })
    ..add('op_category/exposes-snake-and-camel-identifiers', (_) {
      const expectedPairs = <OpCategory, (String, String)>{
        OpCategory.stack: ('stack', 'stack'),
        OpCategory.variable: ('variable', 'variable'),
        OpCategory.arithmetic: ('arithmetic', 'arithmetic'),
        OpCategory.comparison: ('comparison', 'comparison'),
        OpCategory.controlFlow: ('control_flow', 'controlFlow'),
        OpCategory.function_: ('function', 'function'),
        OpCategory.collection: ('collection', 'collection'),
        OpCategory.subscriptAttribute: (
          'subscript_attribute',
          'subscriptAttribute',
        ),
        OpCategory.iteration: ('iteration', 'iteration'),
        OpCategory.module: ('module', 'module'),
        OpCategory.io: ('io', 'io'),
        OpCategory.vmControl: ('vm_control', 'vmControl'),
      };

      for (final category in OpCategory.values) {
        final expected = expectedPairs[category]!;
        expect(category.id).toBe(expected.$1);
        expect(category.camelName).toBe(expected.$2);
        expect(category.toString()).toBe(category.id);
      }
      return const Pass();
    })
    ..add('provider_functions/allOps-returns-61-in-canonical-order', (_) {
      final ops = allOps();
      expect(ops.length).toBe(61);
      expect(ops.length).toBe(Op.values.length);
      for (var i = 0; i < ops.length; i++) {
        expect(ops[i]).toBe(Op.values[i]);
      }

      // Assert defensive copy
      ops.clear();
      expect(ops.isEmpty).toBeTruthy();
      expect(allOps().length).toBe(61);
      return const Pass();
    })
    ..add('provider_functions/opFromByte-resolves-all-61-opcodes', (_) {
      for (final op in Op.values) {
        final resolved = opFromByte(op.byteValue);
        expect(resolved).toBe(op);
      }
      return const Pass();
    })
    ..add('provider_functions/opFromByte-returns-null-for-holes-and-oob', (_) {
      expect(opFromByte(-1)).toBeNull();
      expect(opFromByte(256)).toBeNull();
      expect(opFromByte(1000)).toBeNull();
      expect(opFromByte(0x00)).toBeNull(); // 0x00 is unassigned hole
      expect(opFromByte(0x07)).toBeNull(); // Hole in stack group
      expect(opFromByte(0x16)).toBeNull(); // Hole in variable group
      expect(opFromByte(0xFE)).toBeNull(); // Hole before halt
      return const Pass();
    })
    ..add('provider_functions/opCategoryFromByte-returns-category-or-null',
        (_) {
      expect(opCategoryFromByte(0x01)).toBe(OpCategory.stack);
      expect(opCategoryFromByte(0x20)).toBe(OpCategory.arithmetic);
      expect(opCategoryFromByte(0xFF)).toBe(OpCategory.vmControl);
      expect(opCategoryFromByte(0x00)).toBeNull();
      expect(opCategoryFromByte(-1)).toBeNull();
      expect(opCategoryFromByte(256)).toBeNull();
      return const Pass();
    })
    ..add('provider_functions/opFromSymbol-resolves-all-61-or-null', (_) {
      for (final op in Op.values) {
        expect(opFromSymbol(op.symbol)).toBe(op);
      }
      expect(opFromSymbol('Unknown')).toBeNull();
      expect(opFromSymbol('')).toBeNull();
      expect(opFromSymbol('loadconst')).toBeNull(); // case sensitive
      return const Pass();
    })
    ..add('operator_mappings/binaryOpMap-12-operators-fresh-map', (_) {
      final map = binaryOpMap();
      expect(map.length).toBe(12);
      expect(map['+']).toBe(Op.add);
      expect(map['-']).toBe(Op.sub);
      expect(map['*']).toBe(Op.mul);
      expect(map['/']).toBe(Op.div);
      expect(map['//']).toBe(Op.floorDiv);
      expect(map['%']).toBe(Op.mod);
      expect(map['**']).toBe(Op.power);
      expect(map['&']).toBe(Op.bitAnd);
      expect(map['|']).toBe(Op.bitOr);
      expect(map['^']).toBe(Op.bitXor);
      expect(map['<<']).toBe(Op.lShift);
      expect(map['>>']).toBe(Op.rShift);

      // Test mutation isolation
      map.clear();
      expect(binaryOpMap().length).toBe(12);
      expect(binaryOpcode('+')).toBe(Op.add);
      return const Pass();
    })
    ..add('operator_mappings/compareOpMap-8-operators-fresh-map', (_) {
      final map = compareOpMap();
      expect(map.length).toBe(8);
      expect(map['==']).toBe(Op.cmpEq);
      expect(map['!=']).toBe(Op.cmpNe);
      expect(map['<']).toBe(Op.cmpLt);
      expect(map['>']).toBe(Op.cmpGt);
      expect(map['<=']).toBe(Op.cmpLe);
      expect(map['>=']).toBe(Op.cmpGe);
      expect(map['in']).toBe(Op.cmpIn);
      expect(map['not in']).toBe(Op.cmpNotIn);

      map['=='] = Op.halt;
      expect(compareOpMap()['==']).toBe(Op.cmpEq);
      expect(compareOpcode('==')).toBe(Op.cmpEq);
      return const Pass();
    })
    ..add('operator_mappings/augmentedAssignMap-12-operators-fresh-map', (_) {
      final map = augmentedAssignMap();
      expect(map.length).toBe(12);
      expect(map['+=']).toBe(Op.add);
      expect(map['-=']).toBe(Op.sub);
      expect(map['*=']).toBe(Op.mul);
      expect(map['/=']).toBe(Op.div);
      expect(map['//=']).toBe(Op.floorDiv);
      expect(map['%=']).toBe(Op.mod);
      expect(map['**=']).toBe(Op.power);
      expect(map['&=']).toBe(Op.bitAnd);
      expect(map['|=']).toBe(Op.bitOr);
      expect(map['^=']).toBe(Op.bitXor);
      expect(map['<<=']).toBe(Op.lShift);
      expect(map['>>=']).toBe(Op.rShift);

      map.remove('+=');
      expect(augmentedAssignMap().containsKey('+=')).toBeTruthy();
      expect(augmentedAssignOpcode('+=')).toBe(Op.add);
      return const Pass();
    })
    ..add('operator_mappings/unaryOpMap-2-operators-fresh-map', (_) {
      final map = unaryOpMap();
      expect(map.length).toBe(2);
      expect(map['-']).toBe(Op.negate);
      expect(map['~']).toBe(Op.bitNot);

      map.clear();
      expect(unaryOpMap().length).toBe(2);
      expect(unaryOpcode('-')).toBe(Op.negate);
      return const Pass();
    })
    ..add('operator_mappings/unknown-operators-return-null', (_) {
      expect(binaryOpcode('@')).toBeNull();
      expect(binaryOpcode('++')).toBeNull();
      expect(compareOpcode('IN')).toBeNull();
      expect(compareOpcode('not  in')).toBeNull();
      expect(augmentedAssignOpcode(':=')).toBeNull();
      expect(unaryOpcode('+')).toBeNull();
      expect(unaryOpcode('not')).toBeNull();
      return const Pass();
    })
    ..add('rule20_diagnostics/InvalidByteException-invariants', (_) {
      const ex = InvalidByteException();
      expect(ex.code).toBe(StarlarkCompilerErrorCode.invalidByte);
      expect(ex.code.id).toBe('invalid-byte');
      expect(ex.message).toBe(StarlarkCompilerMessages.invalidByte);
      expect(ex.toString()).toContain('invalid-byte');
      return const Pass();
    })
    ..add('rule20_diagnostics/UnknownOpcodeException-invariants', (_) {
      const ex = UnknownOpcodeException();
      expect(ex.code).toBe(StarlarkCompilerErrorCode.unknownOpcode);
      expect(ex.code.id).toBe('unknown-opcode');
      expect(ex.message).toBe(StarlarkCompilerMessages.unknownOpcode);
      expect(ex.toString()).toContain('unknown-opcode');
      return const Pass();
    })
    ..add('rule20_diagnostics/UnknownOperatorException-invariants', (_) {
      const ex = UnknownOperatorException();
      expect(ex.code).toBe(StarlarkCompilerErrorCode.unknownOperator);
      expect(ex.code.id).toBe('unknown-operator');
      expect(ex.message).toBe(StarlarkCompilerMessages.unknownOperator);
      expect(ex.toString()).toContain('unknown-operator');
      return const Pass();
    })
    ..add('rule20_diagnostics/InvalidCorpusException-factory-variants', (_) {
      const ex1 = InvalidCorpusException.byteLimitExceeded();
      expect(ex1.code).toBe(StarlarkCompilerErrorCode.invalidCorpus);
      expect(ex1.code.id).toBe('invalid-corpus');
      expect(ex1.message).toBe(
        StarlarkCompilerMessages.corpusByteLimitExceeded,
      );

      const ex2 = InvalidCorpusException.malformedTransport();
      expect(ex2.code).toBe(StarlarkCompilerErrorCode.invalidCorpus);
      expect(ex2.message).toBe(
        StarlarkCompilerMessages.corpusMalformedTransport,
      );

      const ex3 = InvalidCorpusException.schemaViolation();
      expect(ex3.code).toBe(StarlarkCompilerErrorCode.invalidCorpus);
      expect(ex3.message).toBe(StarlarkCompilerMessages.corpusSchemaViolation);
      return const Pass();
    })
    ..add('rule20_diagnostics/centralized-placeholders', (_) {
      expect(StarlarkCompilerMessages.redacted).toBe('<redacted>');
      expect(StarlarkCompilerMessages.invalid).toBe('<invalid>');
      return const Pass();
    })
    ..add('security_resilience/class1-bounded-memory-and-envelope', (_) {
      expect(maxCorpusBytes).toBe(131072);
      expect(maxJsonNestingDepth).toBe(8);
      expect(expectedHoleCount).toBe(195);
      expect(expectedDecodeCount).toBe(256);
      return const Pass();
    })
    ..add('security_resilience/class2-lexical-character-encoding', (_) {
      expect(minSurrogateCodePoint).toBe(0xD800);
      expect(maxSurrogateCodePoint).toBe(0xDFFF);
      expect(minHighSurrogate).toBe(0xD800);
      expect(maxHighSurrogate).toBe(0xDBFF);
      expect(minLowSurrogate).toBe(0xDC00);
      expect(maxLowSurrogate).toBe(0xDFFF);
      return const Pass();
    })
    ..add('security_resilience/class3-deterministic-fresh-state', (_) {
      final list1 = allOps();
      final list2 = allOps();
      expect(identical(list1, list2)).toBeFalsy();

      final map1 = binaryOpMap();
      final map2 = binaryOpMap();
      expect(identical(map1, map2)).toBeFalsy();
      return const Pass();
    })
    ..add('security_resilience/class4-closed-diagnostic-catalog', (_) {
      const exceptions = <StarlarkCompilerException>[
        InvalidByteException(),
        UnknownOpcodeException(),
        UnknownOperatorException(),
        InvalidCorpusException.byteLimitExceeded(),
        InvalidCorpusException.malformedTransport(),
        InvalidCorpusException.schemaViolation(),
      ];
      for (final ex in exceptions) {
        expect(ex.message.isNotEmpty).toBeTruthy();
        expect(ex.message.contains('%s')).toBeFalsy();
        expect(ex.message.contains('%d')).toBeFalsy();
        expect(ex.message.contains('<script>')).toBeFalsy();
      }
      return const Pass();
    })
    ..add('security_resilience/class5-adversarial-transport-resilience', (_) {
      expect(minByteValue).toBe(0x00);
      expect(maxByteValue).toBe(0xFF);
      expect(stp01SchemaVersion).toBe(1);
      expect(stp01Profile).toBe('standalone-provider-v1');
      return const Pass();
    })
    ..add('prng_property/200-case-cross-validation', (_) {
      final rng = Random(0x5741524C41524B); // 'STARLARK'

      for (var i = 0; i < 200; i++) {
        // 1. Random byte query
        final queryByte = rng.nextInt(300) - 20; // range [-20, 279]
        final op = opFromByte(queryByte);
        final cat = opCategoryFromByte(queryByte);

        if (queryByte < 0 || queryByte > 255) {
          expect(op).toBeNull();
          expect(cat).toBeNull();
        } else if (op != null) {
          expect(op.byteValue).toBe(queryByte);
          expect(cat).toBe(op.category);
          expect(opByte(op)).toBe(queryByte);
          expect(opSymbol(op)).toBe(op.symbol);
          expect(opCategory(op)).toBe(op.category);
          expect(opFromSymbol(op.symbol)).toBe(op);
        } else {
          expect(cat).toBeNull();
        }

        // 2. Random operator query
        const allOpSymbols = [
          '+',
          '-',
          '*',
          '/',
          '//',
          '%',
          '**',
          '&',
          '|',
          '^',
          '<<',
          '>>',
          '==',
          '!=',
          '<',
          '>',
          '<=',
          '>=',
          'in',
          'not in',
          '+=',
          '-=',
          '*=',
          '/=',
          '//=',
          '%=',
          '**=',
          '&=',
          '|=',
          '^=',
          '<<=',
          '>>=',
          '-',
          '~',
          '@',
          '++',
          ':=',
          'not',
          'unknown',
          '',
        ];
        final opSym = allOpSymbols[rng.nextInt(allOpSymbols.length)];
        final bOp = binaryOpcode(opSym);
        final cOp = compareOpcode(opSym);
        final aOp = augmentedAssignOpcode(opSym);
        final uOp = unaryOpcode(opSym);

        if (bOp != null) {
          expect(binaryOpMap()[opSym]).toBe(bOp);
        }
        if (cOp != null) {
          expect(compareOpMap()[opSym]).toBe(cOp);
        }
        if (aOp != null) {
          expect(augmentedAssignMap()[opSym]).toBe(aOp);
        }
        if (uOp != null) {
          expect(unaryOpMap()[opSym]).toBe(uOp);
        }
      }
      return const Pass();
    });
}

Future<void> main(List<String> args) async {
  final suite = Suite();
  registerStarlarkCompilerTests(suite);
  exitCode = await runMain(suite, args);
}
