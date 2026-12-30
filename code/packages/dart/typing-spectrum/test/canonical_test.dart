/// Mirrors of the reference `canonical` tests.
library;

import 'package:coding_adventures_typing_spectrum/typing_spectrum.dart';
import 'package:test/test.dart';

void main() {
  group('canonical', () {
    test('canonical type passes through', () {
      for (final ty in allCanonicalTypes) {
        expect(
          mapFrontendType(ty, 'any'),
          equals(ty),
          reason: 'canonical type $ty not passed through',
        );
      }
    });

    test('any is not canonical', () {
      expect(isCanonical('any'), isFalse);
    });

    test('all canonical types are canonical', () {
      for (final ty in allCanonicalTypes) {
        expect(
          isCanonical(ty),
          isTrue,
          reason: '$ty not recognised as canonical',
        );
      }
    });

    test('twig int maps to i64', () {
      expect(mapFrontendType('int', 'twig'), equals('i64'));
      expect(mapFrontendType('integer', 'twig'), equals('i64'));
    });

    test('twig float maps to f64', () {
      expect(mapFrontendType('float', 'twig'), equals('f64'));
      expect(mapFrontendType('double', 'twig'), equals('f64'));
    });

    test('twig bool maps to bool', () {
      expect(mapFrontendType('bool', 'twig'), equals('bool'));
      expect(mapFrontendType('boolean', 'twig'), equals('bool'));
    });

    test('twig string maps to str', () {
      expect(mapFrontendType('string', 'twig'), equals('str'));
      expect(mapFrontendType('String', 'twig'), equals('str'));
    });

    test('twig nil maps to nil', () {
      expect(mapFrontendType('nil', 'twig'), equals('nil'));
      expect(mapFrontendType('null', 'twig'), equals('nil'));
    });

    test('twig symbol', () {
      expect(mapFrontendType('symbol', 'twig'), equals('symbol'));
    });

    test('twig closure', () {
      expect(mapFrontendType('closure', 'twig'), equals('closure'));
      expect(mapFrontendType('lambda', 'twig'), equals('closure'));
    });

    test('typescript number is f64', () {
      expect(mapFrontendType('number', 'typescript'), equals('f64'));
    });

    test('typescript boolean is bool', () {
      expect(mapFrontendType('boolean', 'typescript'), equals('bool'));
    });

    test('typescript string is str', () {
      expect(mapFrontendType('string', 'typescript'), equals('str'));
    });

    test('typescript null is nil', () {
      expect(mapFrontendType('null', 'typescript'), equals('nil'));
      expect(mapFrontendType('undefined', 'typescript'), equals('nil'));
    });

    test('ruby integer is i64', () {
      expect(mapFrontendType('Integer', 'ruby'), equals('i64'));
    });

    test('ruby float is f64', () {
      expect(mapFrontendType('Float', 'ruby'), equals('f64'));
    });

    test('ruby trueclass is bool', () {
      expect(mapFrontendType('TrueClass', 'ruby'), equals('bool'));
      expect(mapFrontendType('FalseClass', 'ruby'), equals('bool'));
    });

    test('ruby nilclass is nil', () {
      expect(mapFrontendType('NilClass', 'ruby'), equals('nil'));
    });

    test('ruby symbol is symbol', () {
      expect(mapFrontendType('Symbol', 'ruby'), equals('symbol'));
    });

    test('ruby proc is closure', () {
      expect(mapFrontendType('Proc', 'ruby'), equals('closure'));
    });

    test('hack int is i64', () {
      expect(mapFrontendType('int', 'hack'), equals('i64'));
    });

    test('hack float is f64', () {
      expect(mapFrontendType('float', 'hack'), equals('f64'));
    });

    test('hack bool is bool', () {
      expect(mapFrontendType('bool', 'hack'), equals('bool'));
    });

    test('hack null is nil', () {
      expect(mapFrontendType('null', 'hack'), equals('nil'));
    });

    test('python int is i64', () {
      expect(mapFrontendType('int', 'python'), equals('i64'));
    });

    test('python none is nil', () {
      expect(mapFrontendType('None', 'python'), equals('nil'));
      expect(mapFrontendType('NoneType', 'python'), equals('nil'));
    });

    test('python str is str', () {
      expect(mapFrontendType('str', 'python'), equals('str'));
    });

    test('rust primitives pass through', () {
      for (final ty in numericTypes) {
        expect(mapFrontendType(ty, 'rust'), equals(ty));
      }
      expect(mapFrontendType('bool', 'rust'), equals('bool'));
    });

    test('c char maps to u8', () {
      expect(mapFrontendType('char', 'c'), equals('u8'));
    });

    test('c long long maps to i64', () {
      expect(mapFrontendType('long long', 'c'), equals('i64'));
    });

    test('unknown type returns none', () {
      expect(mapFrontendType('Widget', 'twig'), isNull);
      expect(mapFrontendType('AnyRandomClass', 'typescript'), isNull);
    });

    test('unknown language returns none for non canonical', () {
      expect(mapFrontendType('Integer', 'brainfuck'), isNull);
    });
  });
}
