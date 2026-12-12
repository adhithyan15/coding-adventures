/// Self-corpus evaluator for `code/specs/fixtures/test-bootstrap-v1/cases.tfv`
/// (TF01 §4).
///
/// Executes all eight self-corpus operations (`deep_equal`, `error_is`,
/// `failure_id_valid`, `splitmix64`, `fnv1a64`, `shuffle`, `sub_seed`,
/// `tfv_reject`) against a [Suite] and reports malformed records with
/// [fidCorpusMalformed] and disagreements with [fidCorpusMismatch].
library;

import 'dart:typed_data';

import 'prng.dart';
import 'runner.dart';
import 'tfv.dart';
import 'types.dart';

class _CorpusFormatError implements Exception {
  final String message;
  const _CorpusFormatError(this.message);
}

TfvValue _getField(TfvRecord record, String name) {
  final value = record.fields[name];
  if (value == null) {
    throw _CorpusFormatError('missing field "$name"');
  }
  return value;
}

String _getText(TfvRecord record, String name) {
  final value = _getField(record, name);
  if (value is! TfvText) {
    throw _CorpusFormatError(
      'expected text for field "$name", got ${value.runtimeType}',
    );
  }
  return value.value;
}

BigInt _getInt(TfvRecord record, String name) {
  final value = _getField(record, name);
  if (value is! TfvInt) {
    throw _CorpusFormatError(
      'expected int for field "$name", got ${value.runtimeType}',
    );
  }
  return value.value;
}

bool _getBool(TfvRecord record, String name) {
  final value = _getField(record, name);
  if (value is! TfvBool) {
    throw _CorpusFormatError(
      'expected bool for field "$name", got ${value.runtimeType}',
    );
  }
  return value.value;
}

Uint8List _getBytes(TfvRecord record, String name) {
  final value = _getField(record, name);
  if (value is! TfvBytes) {
    throw _CorpusFormatError(
      'expected bytes for field "$name", got ${value.runtimeType}',
    );
  }
  return value.value;
}

List<TfvValue> _getList(TfvRecord record, String name) {
  final value = _getField(record, name);
  if (value is! TfvList) {
    throw _CorpusFormatError(
      'expected list for field "$name", got ${value.runtimeType}',
    );
  }
  return value.items;
}

List<BigInt> _getInts(List<TfvValue> values) {
  final out = <BigInt>[];
  for (final v in values) {
    if (v is! TfvInt) {
      throw const _CorpusFormatError('expected int item in list');
    }
    out.add(v.value);
  }
  return out;
}

List<String> _getTexts(List<TfvValue> values) {
  final out = <String>[];
  for (final v in values) {
    if (v is! TfvText) {
      throw const _CorpusFormatError('expected text item in list');
    }
    out.add(v.value);
  }
  return out;
}

Verdict _agree(bool ok, String Function() detail) {
  if (ok) return const Pass();
  return Fail(fidCorpusMismatch, 'disagrees with the corpus: ${detail()}');
}

Verdict _expectVerdict(TfvRecord record, Verdict got) {
  final want = _getText(record, 'verdict');
  var matches = false;
  if (got is Pass && want == 'pass') {
    matches = true;
  } else if (got is Fail && want == 'fail') {
    matches = got.failureId == _getText(record, 'failure_id');
  } else if (want != 'pass' && want != 'fail') {
    throw _CorpusFormatError('unknown verdict "$want"');
  }
  return _agree(matches, () {
    final said = switch (got) {
      Pass() => 'pass',
      Fail(:final failureId, :final message) => 'fail ($failureId: $message)',
    };
    return 'corpus expects $want, the core said $said';
  });
}

/// Evaluates a single parsed self-corpus [record] using [ctx].
Verdict checkCorpusRecord(Ctx ctx, TfvRecord record) {
  final op = _getText(record, 'op');
  switch (op) {
    case 'deep_equal':
      final actual = _getField(record, 'actual');
      final expected = _getField(record, 'expected');
      return _expectVerdict(record, ctx.deepEqual(actual, expected));

    case 'error_is':
      final raisedVal = _getField(record, 'raised');
      final String? raised;
      if (raisedVal is TfvNull) {
        raised = null;
      } else if (raisedVal is TfvText) {
        raised = raisedVal.value;
      } else {
        throw const _CorpusFormatError('raised must be null or text');
      }
      final expectedId = _getText(record, 'expected');
      return _expectVerdict(record, ctx.errorIs(raised, expectedId));

    case 'failure_id_valid':
      final input = _getText(record, 'input');
      final expectedValid = _getBool(record, 'valid');
      final actualValid = isRegisteredFailureId(input);
      return _agree(
        actualValid == expectedValid,
        () => 'failure_id "$input" valid=$actualValid, expected $expectedValid',
      );

    case 'splitmix64':
      final seed = _getInt(record, 'seed');
      final want = _getInts(_getList(record, 'outputs'));
      final rng = SplitMix64(seed);
      final got = [for (var i = 0; i < want.length; i++) rng.nextU64()];
      var matches = got.length == want.length;
      for (var i = 0; matches && i < got.length; i++) {
        if (got[i] != want[i]) matches = false;
      }
      return _agree(matches, () => 'splitmix64 outputs mismatch');

    case 'fnv1a64':
      final input = _getBytes(record, 'input');
      final want = _getInt(record, 'hash');
      final got = fnv1a64(input);
      return _agree(got == want, () => 'got $got, want $want');

    case 'shuffle':
      final seed = _getInt(record, 'seed');
      final ids = _getTexts(_getList(record, 'ids'));
      final want = _getTexts(_getList(record, 'order'));
      final got = shuffleOrder(seed, ids);
      var matches = got.length == want.length;
      for (var i = 0; matches && i < got.length; i++) {
        if (got[i] != want[i]) matches = false;
      }
      return _agree(matches, () => 'shuffle order mismatch: $got');

    case 'sub_seed':
      final seed = _getInt(record, 'seed');
      final testId = _getText(record, 'test_id');
      final want = _getInt(record, 'sub_seed');
      final got = subSeed(seed, testId);
      return _agree(got == want, () => 'got $got, want $want');

    case 'tfv_reject':
      final text = _getText(record, 'text');
      try {
        parseTfvFile(text);
        return const Fail(
          fidCorpusMismatch,
          'the parser accepted a text it must reject',
        );
      } on TfvError {
        return const Pass();
      }

    default:
      throw _CorpusFormatError('unknown op "$op"');
  }
}

/// Builds a [Suite] registering every [TfvRecord] from the self-corpus.
Suite buildSelfCorpusSuite(List<TfvRecord> records) {
  final suite = Suite();
  for (final record in records) {
    suite.add(record.id, (ctx) {
      try {
        return checkCorpusRecord(ctx, record);
      } on _CorpusFormatError catch (err) {
        return Fail(fidCorpusMalformed, err.message);
      }
    });
  }
  return suite;
}
