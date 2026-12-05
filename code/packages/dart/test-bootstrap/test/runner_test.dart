/// Unit and contract tests for PRNG helpers, CLI argument parsing, Suite/Ctx
/// execution, panic containment, YAML escaping, bail-outs, and runMain.
library;

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:test/test.dart' hide expect;

class _ThrowingSink implements StringSink {
  @override
  void write(Object? object) {
    throw StateError('broken pipe');
  }

  @override
  void writeAll(Iterable<dynamic> objects, [String separator = '']) {
    throw StateError('broken pipe');
  }

  @override
  void writeCharCode(int charCode) {
    throw StateError('broken pipe');
  }

  @override
  void writeln([Object? object = '']) {
    throw StateError('broken pipe');
  }
}

void main() {
  group('PRNG, boundedStrict, subSeed, and shuffleOrder', () {
    test('boundedStrict rejects out-of-range n and delegates valid n', () {
      final rng = SplitMix64(BigInt.zero);
      expect(() => boundedStrict(rng, 0)).toThrow(ArgumentError);
      expect(() => boundedStrict(rng, -5)).toThrow(ArgumentError);
      expect(() => boundedStrict(rng, 0x100000001)).toThrow(ArgumentError);
      expect(boundedStrict(rng, 1)).toBe(0);
      final draw = boundedStrict(rng, 0x100000000);
      expect(draw >= 0 && draw < 0x100000000).toBeTruthy();
    });

    test('shuffleOrder sorts by UTF-8 bytes before shuffling', () {
      final a = shuffleOrder(BigInt.from(7), ['zeta', 'alpha', 'mu', 'beta']);
      final b = shuffleOrder(BigInt.from(7), ['alpha', 'beta', 'mu', 'zeta']);
      expect(a).toEqual(b);
      expect(shuffleOrder(BigInt.zero, [])).toEqual(<String>[]);
      expect(shuffleOrder(BigInt.zero, ['only'])).toEqual(['only']);
    });

    test('subSeed produces distinct sub-seeds across distinct ids', () {
      final seen = <BigInt>{};
      for (var i = 0; i < 50; i++) {
        seen.add(subSeed(BigInt.from(42), 'id/$i'));
      }
      expect(seen.length).toBe(50);
    });
  });

  group('parseArgs', () {
    test(
        'accepts defaults, u64 bounds, leading zeros, repeated --seed, --nocapture, --sabotage',
        () {
      final def = parseArgs([]);
      expect(def.seed).toBe(BigInt.zero);
      expect(def.sabotage).toBeFalsy();

      final parsed = parseArgs([
        '--seed',
        '007',
        '--nocapture',
        '--seed',
        '18446744073709551615',
        '--sabotage',
        'always-pass',
      ]);
      expect(parsed.seed).toBe(BigInt.parse('18446744073709551615'));
      expect(parsed.sabotage).toBeTruthy();
    });

    test('rejects invalid CLI invocations with UsageException', () {
      final badInvocations = [
        ['--seed'],
        ['--seed', '+1'],
        ['--seed', ''],
        ['--seed', '18446744073709551616'],
        ['--sabotage'],
        ['--sabotage', 'always-fail'],
        ['--unknown'],
      ];
      for (final args in badInvocations) {
        expect(() => parseArgs(args)).toThrow(UsageException);
      }
      expect(const UsageException('bad').toString())
          .toBe('UsageException: bad');
    });
  });

  group('Suite, Ctx, panic containment, YAML escaping, and bail-outs', () {
    test('empty suite emits 1..0 and passes', () {
      final suite = Suite();
      final out = StringBuffer();
      final summary = suite.run(out: out);
      expect(summary.total).toBe(0);
      expect(summary.exitCode).toBe(0);
      expect(out.toString()).toBe(
        'TAP version 14\n# tf-lane: dart\n# tf-seed: 0\n1..0\n',
      );
    });

    test('invalid or duplicate test IDs bail out before emitting a plan', () {
      for (final badId in ['', 'bad id', 'bad!']) {
        final s = Suite()..add(badId, (_) => const Pass());
        final out = StringBuffer();
        final summary = s.run(out: out);
        expect(summary.bailed).toBeTruthy();
        expect(summary.exitCode).toBe(1);
        expect(out.toString()).toContain('Bail out! invalid test id');
        expect(out.toString()).not.toContain('1..');
      }

      final dup = Suite()
        ..add('same/id', (_) => const Pass())
        ..add('same/id', (_) => const Pass());
      final out = StringBuffer();
      final summary = dup.run(out: out);
      expect(summary.bailed).toBeTruthy();
      expect(out.toString()).toContain('Bail out! duplicate test id "same/id"');
    });

    test(
        'catches escaping throws as panic without leaking exception text to TAP',
        () {
      final suite = Suite()
        ..add('ok-test',
            (ctx) => ctx.deepEqual(TfvInt(BigInt.one), TfvInt(BigInt.one)))
        ..add('panicking', (_) => throw StateError('SECRET_REPRO_INPUT_999'));
      final out = StringBuffer();
      final errOut = StringBuffer();
      final summary = suite.run(out: out, errOut: errOut);
      expect(summary.exitCode).toBe(1);
      expect(summary.passed).toBe(1);
      expect(summary.failed).toBe(1);
      expect(out.toString()).toContain('failure_id: "panic"');
      expect(out.toString()).not.toContain('SECRET_REPRO_INPUT_999');
      expect(errOut.toString()).toContain('SECRET_REPRO_INPUT_999');
      expect(summary.outcomes.any((o) => o.id == 'ok-test' && o.passed))
          .toBeTruthy();
    });

    test(
        'sabotage masks Ctx.deepEqual and Ctx.errorIs but not panics or direct Fail',
        () {
      final suite = Suite()
        ..add('eq',
            (ctx) => ctx.deepEqual(const TfvBool(true), const TfvBool(false)))
        ..add('err', (ctx) => ctx.errorIs(null, 'E'))
        ..add('boom', (_) => throw StateError('still fails'));
      final out = StringBuffer();
      final summary = suite.run(
        options: Options(sabotage: true),
        out: out,
      );
      expect(summary.passed).toBe(2);
      expect(summary.failed).toBe(1);
      expect(summary.exitCode).toBe(1);
    });

    test('unregistered failure_id triggers Bail out! at serialization boundary',
        () {
      final suite = Suite()
        ..add('a-pass', (_) => const Pass())
        ..add(
            'b-bad', (_) => const Fail('unregistered-secret-id', 'SECRET_MSG'))
        ..add('c-after', (_) => const Pass());
      final out = StringBuffer();
      final summary = suite.run(options: Options(seed: BigInt.zero), out: out);
      expect(summary.bailed).toBeTruthy();
      expect(summary.exitCode).toBe(1);
      expect(out.toString()).toContain('Bail out! invalid failure id');
      expect(out.toString()).not.toContain('unregistered-secret-id');
      expect(out.toString()).not.toContain('SECRET_MSG');
    });

    test(
        'yamlQuote keeps TAP line structure safe for all U+0000..U+2FFF scalars',
        () {
      final suite = Suite()
        ..add('evil', (_) {
          final sb = StringBuffer();
          for (var cp = 0; cp <= 0x2fff; cp++) {
            sb.writeCharCode(cp);
          }
          sb.write('\nok 99 - forged\nnot ok 100 - forged\n"\\');
          return Fail(fidNotDeepEqual, sb.toString());
        });
      final out = StringBuffer();
      suite.run(out: out);
      final lines = out.toString().split('\n');
      for (final line in lines) {
        expect(line.startsWith('ok 99')).toBeFalsy();
        expect(line.startsWith('not ok 100')).toBeFalsy();
      }
      final quoted = yamlQuote('a"b\\c\nd\te\rf\u0085\u2028\u2029\ufeff');
      expect(quoted).toBe(r'"a\"b\\c\nd\te\rf\u0085\u2028\u2029\ufeff"');
    });

    test('runMain returns 0 on pass, 1 on fail/write error, and 2 on bad args',
        () async {
      final passSuite = Suite()..add('t1', (_) => const Pass());
      final out1 = StringBuffer();
      final err1 = StringBuffer();
      expect(await runMain(passSuite, [], out: out1, errOut: err1)).toBe(0);

      final outBad = StringBuffer();
      final errBad = StringBuffer();
      expect(
        await runMain(passSuite, ['--bogus'], out: outBad, errOut: errBad),
      ).toBe(usageExit);
      expect(outBad.toString()).toBe('');
      expect(errBad.toString()).toContain('unknown argument');

      final errWrite = StringBuffer();
      expect(
        await runMain(passSuite, [], out: _ThrowingSink(), errOut: errWrite),
      ).toBe(1);
      expect(errWrite.toString()).toContain('failed writing TAP output');

      final outFlush = StringBuffer();
      final errFlush = StringBuffer();
      expect(
        await runMain(
          passSuite,
          [],
          out: outFlush,
          errOut: errFlush,
          flushOut: () => Future.error(StateError('ENOSPC')),
        ),
      ).toBe(1);
    });
  });
}
