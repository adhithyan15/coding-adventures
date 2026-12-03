/// Level 0 test runner, CLI parser, panic containment, and TAP v14 reporter
/// (TF01 §5, §6, §8.3).
///
/// ```text
///   ids ──sort UTF-8──► shuffle SplitMix64(runSeed) ──► run each:
///        Ctx(seed: subSeed(runSeed, id)) → body(ctx) → Verdict
///        uncaught throws become Fail('panic', 'the test panicked')
///   ──► TAP v14 on out; exit 0 (all pass), 1 (fail/bail/io error), 2 (usage)
/// ```
library;

import 'dart:io';

import 'prng.dart';
import 'types.dart';
import 'verdict.dart' as core;

/// Lane identifier emitted in `# tf-lane:`.
const String tfLane = 'dart';

/// Exit status when command-line arguments cannot be parsed.
const int usageExit = 2;

final RegExp _validTestIdPattern = RegExp(r'^[A-Za-z0-9._/-]+$');
final RegExp _decimalDigitsPattern = RegExp(r'^[0-9]+$');
final BigInt _maxU64 = (BigInt.one << 64) - BigInt.one;

/// Exception raised when CLI arguments violate TF01 §5.3 / §8.3.
class UsageException implements Exception {
  /// Description of the malformed argument.
  final String message;

  /// Creates a CLI usage error.
  const UsageException(this.message);

  @override
  String toString() => 'UsageException: $message';
}

/// Parsed runner options.
class Options {
  /// Run seed controlling test order and per-test sub-seeds (`0 <= seed < 2^64`).
  final BigInt seed;

  /// Whether `--sabotage always-pass` is enabled (TF01 §6).
  final bool sabotage;

  /// Creates runner options (defaults to seed `0`, sabotage disabled).
  Options({BigInt? seed, this.sabotage = false}) : seed = seed ?? BigInt.zero;
}

/// Parses command-line flags according to TF01 §8.3 item 7.
///
/// Accepts:
/// - `--seed <decimal u64>` (ASCII digits only; repeated `--seed` keeps last)
/// - `--sabotage always-pass`
/// - `--nocapture` (ignored for build-tool compatibility)
///
/// Throws [UsageException] on any other argument or malformed value.
Options parseArgs(List<String> args) {
  var seed = BigInt.zero;
  var sabotage = false;

  for (var i = 0; i < args.length; i++) {
    final arg = args[i];
    if (arg == '--seed') {
      i++;
      if (i >= args.length) {
        throw const UsageException('--seed needs a value');
      }
      final raw = args[i];
      if (!_decimalDigitsPattern.hasMatch(raw)) {
        throw UsageException('--seed needs a decimal u64, got "$raw"');
      }
      final parsed = BigInt.parse(raw);
      if (parsed > _maxU64) {
        throw UsageException('--seed "$raw" does not fit in a u64');
      }
      seed = parsed;
    } else if (arg == '--sabotage') {
      i++;
      if (i >= args.length || args[i] != 'always-pass') {
        throw const UsageException('--sabotage needs the mode always-pass');
      }
      sabotage = true;
    } else if (arg == '--nocapture') {
      // Ignored per TF01 §5.3.
    } else {
      throw UsageException('unknown argument "$arg"');
    }
  }

  return Options(seed: seed, sabotage: sabotage);
}

/// Per-test execution context passed to each registered test body.
///
/// Tests invoke [deepEqual] and [errorIs] through [Ctx] rather than calling
/// the verdict core directly so `--sabotage always-pass` can intercept them.
class Ctx {
  /// Isolated sub-seed derived from `runSeed` and the test's ID.
  final BigInt seed;

  /// Whether sabotage mode is active.
  final bool sabotage;

  /// Creates a per-test context.
  const Ctx({required this.seed, required this.sabotage});

  /// Delegates to `deepEqual`, or returns [Pass] under sabotage mode.
  Verdict deepEqual(TfvValue actual, TfvValue expected) {
    if (sabotage) return const Pass();
    return core.deepEqual(actual, expected);
  }

  /// Delegates to `errorIs`, or returns [Pass] under sabotage mode.
  Verdict errorIs(String? raised, String expectedId) {
    if (sabotage) return const Pass();
    return core.errorIs(raised, expectedId);
  }
}

/// Callback signature for a Level 0 test body.
typedef TestBody = Verdict Function(Ctx ctx);

/// Recorded result of executing one test in the suite.
class Outcome {
  /// Test identifier.
  final String id;

  /// Verdict reported by the runner.
  final Verdict verdict;

  /// Creates an [Outcome].
  const Outcome({required this.id, required this.verdict});

  /// Whether the runner reported `ok` for this test.
  bool get passed => verdict is Pass;
}

/// Aggregate result of running a [Suite].
class Summary {
  /// Number of registered tests (0 when bailed during registration).
  final int total;

  /// Count of tests reported `ok`.
  final int passed;

  /// Count of tests reported `not ok`.
  final int failed;

  /// Whether a registration error or invalid failure ID halted the run.
  final bool bailed;

  /// Recorded outcomes in execution order.
  final List<Outcome> outcomes;

  /// Creates a run [Summary].
  const Summary({
    required this.total,
    required this.passed,
    required this.failed,
    required this.bailed,
    required this.outcomes,
  });

  /// Process exit code: `0` when every test passed without bailing, else `1`.
  int get exitCode => (bailed || failed > 0) ? 1 : 0;
}

/// Formats [text] as a YAML double-quoted scalar (TF01 §5.3, §8.3 item 8).
///
/// Escapes quotes, backslashes, ASCII control characters, C1 controls
/// (including `U+0085` NEL), `U+2028` (LS), `U+2029` (PS), and `U+FEFF` (BOM)
/// so a failure message can never terminate the YAML block or forge a TAP line.
String yamlQuote(String text) {
  final buf = StringBuffer('"');
  for (final rune in text.runes) {
    switch (rune) {
      case 0x22: // '"'
        buf.write(r'\"');
      case 0x5c: // '\'
        buf.write(r'\\');
      case 0x0a: // '\n'
        buf.write(r'\n');
      case 0x09: // '\t'
        buf.write(r'\t');
      case 0x0d: // '\r'
        buf.write(r'\r');
      default:
        final isControl = rune <= 0x1f || (rune >= 0x7f && rune <= 0x9f);
        final isUnicodeLineBreak =
            rune == 0x2028 || rune == 0x2029 || rune == 0xfeff;
        if (isControl || isUnicodeLineBreak) {
          buf.write('\\u${rune.toRadixString(16).padLeft(4, '0')}');
        } else {
          buf.write(String.fromCharCode(rune));
        }
    }
  }
  buf.write('"');
  return buf.toString();
}

/// A collection of uniquely named Level 0 tests.
class Suite {
  final List<(String, TestBody)> _tests = [];
  final Set<String> _seenIds = {};
  final List<String> _problems = [];

  /// Registers a test with identifier [id] matching `[A-Za-z0-9._/-]+`.
  ///
  /// Invalid or duplicate IDs are recorded and cause [run] to emit a single
  /// `Bail out!` line before emitting any plan or executing any test.
  void add(String id, TestBody body) {
    if (id.isEmpty || !_validTestIdPattern.hasMatch(id)) {
      _problems.add('invalid test id "$id"');
      return;
    }
    if (!_seenIds.add(id)) {
      _problems.add('duplicate test id "$id"');
      return;
    }
    _tests.add((id, body));
  }

  /// Executes all registered tests in deterministic shuffled order, writing
  /// TAP v14 output to [out].
  ///
  /// [onFlush] is invoked immediately after writing the `1..N` plan line (and
  /// at bail-out or completion) so streaming sinks surface the plan before any
  /// test executes.
  Summary run({
    Options? options,
    required StringSink out,
    StringSink? errOut,
    void Function()? onFlush,
  }) {
    final opts = options ?? Options();
    final outcomes = <Outcome>[];

    out.write('TAP version 14\n');
    out.write('# tf-lane: $tfLane\n');
    out.write('# tf-seed: ${opts.seed}\n');

    if (_problems.isNotEmpty) {
      out.write('Bail out! ${_problems.join('; ')}\n');
      onFlush?.call();
      return Summary(
        total: _tests.length,
        passed: 0,
        failed: 0,
        bailed: true,
        outcomes: outcomes,
      );
    }

    final bodyById = <String, TestBody>{
      for (final (id, body) in _tests) id: body,
    };
    final order = shuffleOrder(opts.seed, [
      for (final (id, _) in _tests) id,
    ]);

    out.write('1..${order.length}\n');
    onFlush?.call();

    var passed = 0;
    var failed = 0;

    for (var i = 0; i < order.length; i++) {
      final number = i + 1;
      final id = order[i];
      final body = bodyById[id]!;
      final ctx = Ctx(
        seed: subSeed(opts.seed, id),
        sabotage: opts.sabotage,
      );

      Verdict verdict;
      try {
        verdict = body(ctx);
      } catch (err) {
        // Never leak the exception's own message into TAP output (TF01 §5.2).
        errOut?.write('$err\n');
        verdict = const Fail(fidPanic, 'the test panicked');
      }

      switch (verdict) {
        case Pass():
          passed++;
          outcomes.add(Outcome(id: id, verdict: verdict));
          out.write('ok $number - $id\n');

        case Fail(:final failureId, :final message):
          // Enforce the closed vocabulary at the TAP serialization boundary
          // so directly constructed unregistered Fail values cannot escape.
          if (!isRegisteredFailureId(failureId)) {
            out.write('Bail out! invalid failure id\n');
            onFlush?.call();
            return Summary(
              total: order.length,
              passed: passed,
              failed: failed,
              bailed: true,
              outcomes: outcomes,
            );
          }
          failed++;
          outcomes.add(Outcome(id: id, verdict: verdict));
          out.write('not ok $number - $id\n');
          out.write('  ---\n');
          out.write('  failure_id: ${yamlQuote(failureId)}\n');
          out.write('  message: ${yamlQuote(message)}\n');
          out.write('  ...\n');
      }
    }

    onFlush?.call();
    return Summary(
      total: order.length,
      passed: passed,
      failed: failed,
      bailed: false,
      outcomes: outcomes,
    );
  }
}

/// Runs [suite] as a standalone CLI entry point and returns its exit code.
///
/// Exit codes:
/// - `0`: every test passed and output flushed cleanly
/// - `1`: at least one test failed, the run bailed out, or stdout failed
/// - `2`: command-line arguments were invalid (stdout stays empty)
Future<int> runMain(
  Suite suite,
  List<String> args, {
  StringSink? out,
  StringSink? errOut,
  Future<void> Function()? flushOut,
}) async {
  final errSink = errOut ?? stderr;
  final Options options;
  try {
    options = parseArgs(args);
  } on UsageException catch (err) {
    errSink.write('test-bootstrap: ${err.message}\n');
    errSink.write(
      'usage: <test binary> [--seed <u64>] [--sabotage always-pass]\n',
    );
    return usageExit;
  }

  final outSink = out ?? stdout;
  final flusher = flushOut ?? (out == null ? stdout.flush : null);
  try {
    final summary = suite.run(
      options: options,
      out: outSink,
      errOut: errSink,
    );
    if (flusher != null) {
      await flusher();
    }
    return summary.exitCode;
  } catch (err) {
    errSink.write('test-bootstrap: failed writing TAP output ($err)\n');
    return 1;
  }
}
