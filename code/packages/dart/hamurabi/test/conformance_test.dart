// conformance_test.dart — Conformance tests for Hamurabi against cases.json
import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_hamurabi/coding_adventures_hamurabi.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

File _findCasesJson() {
  const candidates = [
    '../../../specs/fixtures/hamurabi-v1/cases.json',
    '../../specs/fixtures/hamurabi-v1/cases.json',
    'code/specs/fixtures/hamurabi-v1/cases.json',
  ];
  for (final path in candidates) {
    final f = File(path);
    if (f.existsSync()) return f;
  }
  throw StateError('Could not find cases.json in candidate paths');
}

String _safeId(String raw) => raw.replaceAll(RegExp(r'[^A-Za-z0-9._/-]'), '-');

Future<void> main(List<String> args) async {
  final casesFile = _findCasesJson();
  final rawText = casesFile.readAsStringSync();
  // Quote 64-bit unsigned integers to preserve precision under Dart VM 64-bit signed int limit
  final transformed = rawText.replaceAllMapped(
    RegExp(r'"(rng_state|rng_inc|seed)":\s*(\d+)'),
    (m) => '"${m[1]}": "${m[2]}"',
  );
  final doc = jsonDecode(transformed) as Map<String, dynamic>;
  final cases = doc['cases'] as List<dynamic>;

  final suite = Suite()
    ..add('conformance/corpus-has-at-least-31-cases', (ctx) {
      expect(cases.length).toBeGreaterThanOrEqual(31);
      return const Pass();
    });

  for (final rawCase in cases) {
    final caseMap = rawCase as Map<String, dynamic>;
    final id = caseMap['id'] as String;
    final safeId = _safeId(id);
    final seedStr = caseMap['seed']?.toString();
    final seed = seedStr != null ? BigInt.parse(seedStr).toUnsigned(64) : null;
    final initialJson = caseMap['initial_state'] as Map<String, dynamic>;
    final initialState = HamurabiState.fromJson(initialJson);

    if (caseMap.containsKey('turns')) {
      suite.add('conformance/simulation/$safeId', (ctx) {
        if (seed != null && initialState.year == 1) {
          final generated = newGame(seed);
          expect(generated == initialState).toBeTruthy();
        }

        var currentState = initialState;
        final turns = caseMap['turns'] as List<dynamic>;
        for (final rawTurn in turns) {
          final turnMap = rawTurn as Map<String, dynamic>;
          final order =
              TurnOrder.fromJson(turnMap['order'] as Map<String, dynamic>);
          final expectedState = HamurabiState.fromJson(
            turnMap['expected_state'] as Map<String, dynamic>,
          );
          final expectedReport = turnMap['expected_report'] as String;

          final result = stepYear(currentState, order);
          expect(result.isOk).toBeTruthy();
          final nextState = result.unwrap;
          expect(nextState == expectedState).toBeTruthy();

          final report = formatReport(nextState);
          expect(report).toBe(expectedReport);

          currentState = nextState;
        }
        return const Pass();
      });
    } else if (caseMap.containsKey('expected_error')) {
      suite.add('conformance/refusal/$safeId', (ctx) {
        final order =
            TurnOrder.fromJson(caseMap['order'] as Map<String, dynamic>);
        final expectedErrCode = caseMap['expected_error'] as String;
        final expectedErr = HamurabiError.fromCode(expectedErrCode);

        final valErr = validateOrder(initialState, order);
        expect(valErr == expectedErr).toBeTruthy();

        final stepRes = stepYear(initialState, order);
        expect(stepRes.isErr).toBeTruthy();
        expect(stepRes.unwrapErr == expectedErr).toBeTruthy();
        return const Pass();
      });
    }
  }

  exitCode = await runMain(suite, args);
}
