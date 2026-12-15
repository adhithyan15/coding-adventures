/// Seeded properties for `coding_adventures_cfbwriter`, on the
/// in-lane `pbt` engine: test-reader round-trips, determinism,
/// length and mini-FAT presence models, name truncation, and the
/// empty-file exact size — all fixed-seed.
library;

import 'dart:io';

import 'package:coding_adventures_cfbwriter/cfbwriter.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart'
    hide Fail, Pass, Verdict;
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

import 'cfbwriter_test.dart' as unit;

bool _listsEqual(List<int> a, List<int> b) => unit.listsEqual(a, b);

/// Truncation the writer promises: 31 UTF-16 units, lone surrogates
/// degraded (the model only needs the ASCII-exact cases plus the
/// length bound; the lossy shape is pinned by unit tests).
String _modelTruncate(String name) {
  final units = name.codeUnits;
  if (units.length <= 31) return name;
  return String.fromCharCodes(units.sublist(0, 31));
}

/// Names: printable ASCII of varying length (spanning the 31-unit
/// boundary) plus fixed unicode samples.
Gen<String> genName() => Gen.oneOf([
      Gen.list(0, 48, Gen.u8()).map((bytes) =>
          String.fromCharCodes(bytes.map((b) => 32 + (b % 95)).toList())),
      Gen.constant(''),
      Gen.constant('Workbook'),
      Gen.constant('\u{5}SummaryInformation'),
      Gen.constant('café-Ω'),
      Gen.constant('𝄞' * 40),
    ]);

/// Sizes dense around every boundary (0, mini-sector, sector,
/// cutoff) plus a random tail.
Gen<int> genSize() => Gen.oneOf([
      Gen.constant(0),
      Gen.constant(1),
      Gen.constant(63),
      Gen.constant(64),
      Gen.constant(65),
      Gen.constant(512),
      Gen.constant(4095),
      Gen.constant(4096),
      Gen.constant(4097),
      Gen.integer(BigInt.zero, BigInt.from(6000)).map((b) => b.toInt()),
    ]);

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('props/round-trip', (_) {
      final gen = Gen.list(
        0,
        5,
        Gen.tuple2(genName(), genSize()),
      );
      assertProperty(
        gen,
        (specs) {
          final pairs = <(String, List<int>)>[];
          for (var i = 0; i < specs.length; i++) {
            // Distinct names keep the reader lookup unambiguous.
            pairs.add((
              '${specs[i].$1}#$i',
              List.generate(specs[i].$2, (k) => (k * 31 + i) & 0xFF),
            ));
          }
          // Truncation collisions are the duplicate-name case
          // (pinned by unit tests); skip them here so the lookup
          // stays unambiguous.
          final seen = <String>{};
          for (final (name, _) in pairs) {
            if (!seen.add(_modelTruncate(name).toLowerCase())) return true;
          }
          final bytes = writeCfb(pairs);
          final cf = unit.mustOpen(bytes);
          // The sibling chain preserves insertion order, so stored
          // names align with pairs by index — no truncation model
          // needed for the lookup.
          final stored = cf.streamNames();
          if (stored.length != pairs.length) return false;
          for (var i = 0; i < pairs.length; i++) {
            final got = cf.readStream(stored[i]);
            if (got == null || !_listsEqual(got, pairs[i].$2)) {
              return false;
            }
          }
          return true;
        },
        PbtOptions(numTests: 200, seed: BigInt.from(22001)),
      );
      return const Pass();
    })
    ..add('props/determinism', (_) {
      final gen = Gen.tuple2(
        Gen.list(0, 4, genName()),
        Gen.list(0, 4, genSize()),
      );
      assertProperty(
        gen,
        (t) {
          final n = t.$1.length < t.$2.length ? t.$1.length : t.$2.length;
          final pairs = <(String, List<int>)>[
            for (var i = 0; i < n; i++)
              (
                t.$1[i],
                List.generate(t.$2[i], (k) => (k + i) & 0xFF),
              ),
          ];
          return _listsEqual(writeCfb(pairs), writeCfb(pairs));
        },
        PbtOptions(numTests: 200, seed: BigInt.from(22002)),
      );
      return const Pass();
    })
    ..add('props/length-model', (_) {
      final gen = Gen.list(0, 4, genSize());
      assertProperty(
        gen,
        (sizes) {
          final pairs = <(String, List<int>)>[
            for (var i = 0; i < sizes.length; i++)
              ('s$i', List.filled(sizes[i], i & 0xFF)),
          ];
          final bytes = writeCfb(pairs);
          if ((bytes.length - 512) % 512 != 0) return false;
          if (bytes.length < 1536) return false;
          return true;
        },
        PbtOptions(numTests: 200, seed: BigInt.from(22003)),
      );
      return const Pass();
    })
    ..add('props/empty-file-exact', (_) {
      assertProperty(
        Gen.constant(0),
        (_) => writeCfb([]).length == 1536,
        PbtOptions(numTests: 5, seed: BigInt.from(22004)),
      );
      return const Pass();
    })
    ..add('props/minifat-presence-model', (_) {
      final gen = Gen.list(0, 4, genSize());
      assertProperty(
        gen,
        (sizes) {
          final pairs = <(String, List<int>)>[];
          var anySmall = false;
          for (var i = 0; i < sizes.length; i++) {
            pairs.add(('s$i', List.filled(sizes[i], 1)));
            if (sizes[i] > 0 && sizes[i] < 4096) anySmall = true;
          }
          final bytes = writeCfb(pairs);
          final first = unit.TestCompoundFile(bytes);
          if (anySmall) {
            return first.minifat.isNotEmpty && first.miniStream.isNotEmpty;
          }
          return first.minifat.isEmpty && first.miniStream.isEmpty;
        },
        PbtOptions(numTests: 200, seed: BigInt.from(22005)),
      );
      return const Pass();
    })
    ..add('props/name-model', (_) {
      assertProperty(
        genName(),
        (name) {
          final cf = unit.mustOpen(writeCfb([
            (name, [1])
          ]));
          final got = cf.streamNames()[0];
          if (got.codeUnits.length > 31) return false;
          if (name.codeUnits.length <= 31) return got == name;
          // ASCII overlong names keep the exact 31-unit prefix.
          if (name.codeUnits.every((u) => u < 128)) {
            return got == name.substring(0, 31);
          }
          return true;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(22006)),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
