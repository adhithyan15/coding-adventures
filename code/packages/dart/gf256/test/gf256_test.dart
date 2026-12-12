import 'dart:io';

import 'package:coding_adventures_gf256/coding_adventures_gf256.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

Future<void> main(List<String> args) async {
  final suite = Suite()
    // =========================================================================
    // Table construction
    // =========================================================================
    ..add('log-alog-tables/alog-0', (ctx) {
      expect(alog[0]).toBe(1);
      return const Pass();
    })
    ..add('log-alog-tables/alog-1', (ctx) {
      expect(alog[1]).toBe(2);
      return const Pass();
    })
    ..add('log-alog-tables/alog-7', (ctx) {
      expect(alog[7]).toBe(128);
      return const Pass();
    })
    ..add('log-alog-tables/alog-8-first-reduction', (ctx) {
      // At step 8: 128 * 2 = 256 >= 256, so 256 XOR 0x11D = 256 XOR 285 = 29.
      expect(alog[8]).toBe(29);
      return const Pass();
    })
    ..add('log-alog-tables/alog-255-wraps', (ctx) {
      // The multiplicative group of GF(256)\{0} has order 255, so g^255 = 1.
      expect(alog[255]).toBe(1);
      return const Pass();
    })
    ..add('log-alog-tables/log-1', (ctx) {
      expect(log[1]).toBe(0);
      return const Pass();
    })
    ..add('log-alog-tables/log-2', (ctx) {
      expect(log[2]).toBe(1);
      return const Pass();
    })
    ..add('log-alog-tables/alog-log-inverses', (ctx) {
      // For every x in 1..255: alog[log[x]] = x
      for (int x = 1; x <= 255; x++) {
        expect(alog[log[x]]).toBe(x);
      }
      return const Pass();
    })
    ..add('log-alog-tables/alog-covers-all-255-nonzero', (ctx) {
      // The generator 2 is primitive: its powers are all 255 non-zero elements.
      final set = <int>{};
      for (int i = 0; i < 255; i++) {
        expect(alog[i]).toBeGreaterThan(0);
        expect(alog[i]).toBeLessThan(256);
        set.add(alog[i]);
      }
      expect(set.length).toBe(255);
      return const Pass();
    })
    // =========================================================================
    // Add / Subtract
    // =========================================================================
    ..add('gf-add-subtract/add-is-xor', (ctx) {
      expect(gfAdd(0x53, 0xCA)).toBe(0x53 ^ 0xCA);
      expect(gfAdd(0xFF, 0xFF)).toBe(0);
      expect(gfAdd(0x00, 0x99)).toBe(0x99);
      expect(gfAdd(0x12, 0x34)).toBe(0x12 ^ 0x34);
      return const Pass();
    })
    ..add('gf-add-subtract/own-additive-inverse', (ctx) {
      for (int x = 0; x < 256; x++) {
        expect(gfAdd(x, x)).toBe(0);
      }
      return const Pass();
    })
    ..add('gf-add-subtract/additive-identity', (ctx) {
      for (int x = 0; x < 256; x++) {
        expect(gfAdd(x, 0)).toBe(x);
        expect(gfAdd(0, x)).toBe(x);
      }
      return const Pass();
    })
    ..add('gf-add-subtract/subtract-equals-add', (ctx) {
      // In characteristic 2, -a = a, so a - b = a + b = a XOR b.
      for (int a = 0; a < 256; a += 17) {
        for (int b = 0; b < 256; b += 13) {
          expect(gfSubtract(a, b)).toBe(gfAdd(a, b));
        }
      }
      return const Pass();
    })
    ..add('gf-add-subtract/commutative', (ctx) {
      expect(gfAdd(0x12, 0x34)).toBe(gfAdd(0x34, 0x12));
      expect(gfAdd(0xAB, 0xCD)).toBe(gfAdd(0xCD, 0xAB));
      return const Pass();
    })
    ..add('gf-add-subtract/associative', (ctx) {
      const int a = 0x12, b = 0x34, c = 0x56;
      expect(gfAdd(gfAdd(a, b), c)).toBe(gfAdd(a, gfAdd(b, c)));
      return const Pass();
    })
    // =========================================================================
    // Multiply
    // =========================================================================
    ..add('gf-multiply/zero-annihilation', (ctx) {
      for (int x = 0; x < 256; x++) {
        expect(gfMultiply(0, x)).toBe(0);
        expect(gfMultiply(x, 0)).toBe(0);
      }
      return const Pass();
    })
    ..add('gf-multiply/multiplicative-identity', (ctx) {
      for (int x = 0; x < 256; x++) {
        expect(gfMultiply(x, 1)).toBe(x);
        expect(gfMultiply(1, x)).toBe(x);
      }
      return const Pass();
    })
    ..add('gf-multiply/modular-reduction-2-128', (ctx) {
      // 2 * 128 = 256. Since 256 >= 256, XOR with 0x11D = 285: 256 XOR 285 = 29.
      // This is alog[1 + 7] = alog[8] = 29.
      expect(gfMultiply(2, 128)).toBe(29);
      return const Pass();
    })
    ..add('gf-multiply/commutative', (ctx) {
      for (int a = 0; a < 256; a += 23) {
        for (int b = 0; b < 256; b += 19) {
          expect(gfMultiply(a, b)).toBe(gfMultiply(b, a));
        }
      }
      return const Pass();
    })
    ..add('gf-multiply/associative', (ctx) {
      const int a = 0x12, b = 0x34, c = 0x56;
      expect(gfMultiply(gfMultiply(a, b), c))
          .toBe(gfMultiply(a, gfMultiply(b, c)));
      return const Pass();
    })
    ..add('gf-multiply/distributes-over-add', (ctx) {
      // a * (b + c) = a*b + a*c  (where + = XOR)
      const int a = 0xAB, b = 0xCD, c = 0xEF;
      expect(gfMultiply(a, gfAdd(b, c)))
          .toBe(gfAdd(gfMultiply(a, b), gfMultiply(a, c)));
      return const Pass();
    })
    ..add('gf-multiply/spot-check-0x53-0x8c', (ctx) {
      // 0x53 is the multiplicative inverse of 0x8C under the 0x11D polynomial.
      // (Note: under AES polynomial 0x11B, the pair is 0x53 * 0xCA = 0x01.)
      expect(gfMultiply(0x53, 0x8C)).toBe(1);
      return const Pass();
    })
    // =========================================================================
    // Divide
    // =========================================================================
    ..add('gf-divide/zero-numerator', (ctx) {
      for (int x = 1; x < 256; x++) {
        expect(gfDivide(0, x)).toBe(0);
      }
      return const Pass();
    })
    ..add('gf-divide/divide-by-one', (ctx) {
      for (int x = 1; x < 256; x++) {
        expect(gfDivide(x, 1)).toBe(x);
      }
      return const Pass();
    })
    ..add('gf-divide/divide-self', (ctx) {
      for (int x = 1; x < 256; x++) {
        expect(gfDivide(x, x)).toBe(1);
      }
      return const Pass();
    })
    ..add('gf-divide/inverse-of-multiply', (ctx) {
      for (int a = 1; a < 256; a += 31) {
        for (int b = 1; b < 256; b += 29) {
          expect(gfDivide(gfMultiply(a, b), b)).toBe(a);
        }
      }
      return const Pass();
    })
    ..add('gf-divide/divide-by-zero-throws', (ctx) {
      expect(() => gfDivide(1, 0)).toThrow(ArgumentError);
      expect(() => gfDivide(0, 0)).toThrow(ArgumentError);
      return const Pass();
    })
    // =========================================================================
    // Power
    // =========================================================================
    ..add('gf-power/exp-zero', (ctx) {
      for (int x = 0; x < 256; x++) {
        expect(gfPower(x, 0)).toBe(1);
      }
      return const Pass();
    })
    ..add('gf-power/zero-base-positive-exp', (ctx) {
      for (int n = 1; n <= 10; n++) {
        expect(gfPower(0, n)).toBe(0);
      }
      return const Pass();
    })
    ..add('gf-power/exp-one', (ctx) {
      for (int x = 0; x < 256; x++) {
        expect(gfPower(x, 1)).toBe(x);
      }
      return const Pass();
    })
    ..add('gf-power/matches-alog', (ctx) {
      // The generator g = 2. power(2, i) should equal alog[i].
      for (int i = 0; i <= 254; i++) {
        expect(gfPower(2, i)).toBe(alog[i]);
      }
      return const Pass();
    })
    ..add('gf-power/order-255', (ctx) {
      // g^255 = 1 for the generator g = 2.
      expect(gfPower(2, 255)).toBe(1);
      return const Pass();
    })
    ..add('gf-power/negative-exp-throws', (ctx) {
      expect(() => gfPower(2, -1)).toThrow(ArgumentError);
      return const Pass();
    })
    // =========================================================================
    // Inverse
    // =========================================================================
    ..add('gf-inverse/x-times-inverse', (ctx) {
      for (int x = 1; x <= 255; x++) {
        expect(gfMultiply(x, gfInverse(x))).toBe(1);
      }
      return const Pass();
    })
    ..add('gf-inverse/inverse-of-one', (ctx) {
      expect(gfInverse(1)).toBe(1);
      return const Pass();
    })
    ..add('gf-inverse/involution', (ctx) {
      for (int x = 1; x <= 255; x++) {
        expect(gfInverse(gfInverse(x))).toBe(x);
      }
      return const Pass();
    })
    ..add('gf-inverse/inverse-zero-throws', (ctx) {
      expect(() => gfInverse(0)).toThrow(ArgumentError);
      return const Pass();
    })
    // =========================================================================
    // Constants
    // =========================================================================
    ..add('constants/gf-zero', (ctx) {
      expect(gfZero()).toBe(0);
      return const Pass();
    })
    ..add('constants/gf-one', (ctx) {
      expect(gfOne()).toBe(1);
      return const Pass();
    })
    ..add('constants/primitive-polynomial', (ctx) {
      expect(primitivePolynomial).toBe(0x11D);
      return const Pass();
    })
    ..add('constants/version-defined', (ctx) {
      expect(version.isNotEmpty).toBeTruthy();
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
