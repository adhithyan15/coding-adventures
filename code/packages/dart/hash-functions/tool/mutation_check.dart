import 'dart:io';

const _publicApiTest = 'test/public_api_conformance_test.dart';

final _mutations = <_Mutation>[
  _Mutation(
    name: 'fnv32-prime',
    source: 'lib/src/algorithms.dart',
    before: "BigInt.parse('01000193', radix: 16)",
    after: "BigInt.parse('01000192', radix: 16)",
    testName: 'conformance/exhaustive-outputs',
  ),
  _Mutation(
    name: 'djb2-64-bit-wrap',
    source: 'lib/src/algorithms.dart',
    before: 'hash = ((hash << 5) + hash + BigInt.from(byte)) & _mask64;',
    after: 'hash = (hash << 5) + hash + BigInt.from(byte);',
    testName: 'conformance/djb2-64-bit-wrapping',
  ),
  _Mutation(
    name: 'murmur3-one-byte-tail',
    source: 'lib/src/algorithms.dart',
    before: 'if (tailLength > 0) {',
    after: 'if (tailLength > 1) {',
    testName: 'conformance/murmur3-block-and-tail',
  ),
  _Mutation(
    name: 'parameterized-polynomial-dispatch',
    source: 'lib/src/algorithms.dart',
    before: 'hash = (hash * base + BigInt.from(byte)) % modulus;',
    after: 'hash = (hash * _defaultPolynomialBase + BigInt.from(byte)) '
        '% _defaultPolynomialModulus;',
    testName: 'conformance/exhaustive-outputs',
  ),
  _Mutation(
    name: 'siphash-initialization',
    source: 'lib/src/algorithms.dart',
    before: "BigInt.parse('736f6d6570736575', radix: 16) ^ k0",
    after: "BigInt.parse('736f6d6570736574', radix: 16) ^ k0",
    testName: 'conformance/exhaustive-outputs',
  ),
  _Mutation(
    name: 'unicode-surrogate-validation',
    source: 'lib/src/algorithms.dart',
    before: 'for (var index = 0; index < value.length; index++) {',
    after: 'for (var index = value.length; index < value.length; index++) {',
    testName: 'invalid/string-unpaired-surrogate',
  ),
  _Mutation(
    name: 'analysis-callback-width-validation',
    source: 'lib/src/analysis.dart',
    before: 'if (value < BigInt.zero || value >= upperBound) {',
    after: 'if (false) {',
    testName: 'invalid/avalanche-negative-callback',
  ),
  _Mutation(
    name: 'distribution-chi-square-correction',
    source: 'lib/src/analysis.dart',
    before: 'final numerator = bucketCount * sumSquares - total * total;',
    after: 'final numerator = bucketCount * sumSquares;',
    testName: 'conformance/distribution-sparse-buckets',
  ),
  _Mutation(
    name: 'siphash-wrapper-key-snapshot',
    source: 'lib/src/hash_function.dart',
    before:
        'SipHash24(List<int> key) : _key = List<int>.unmodifiable(_copyKey(key));',
    after: 'SipHash24(List<int> key) : _key = key;',
    testName: 'conformance/siphash-key-snapshot',
  ),
  _Mutation(
    name: 'node-unsafe-number-bucket-modulo',
    source: 'lib/src/analysis.dart',
    before: 'final bucket = value % bucketCount;',
    after: 'final bucket = BigInt.from(value.toInt() % numBuckets);',
    testName: 'conformance/distribution-sparse-buckets',
    nodeOnly: true,
  ),
];

Future<void> main(List<String> arguments) async {
  final selectedMutations = arguments.isEmpty
      ? _mutations
      : _mutations
          .where((mutation) => arguments.contains(mutation.name))
          .toList();
  final unknown = arguments
      .where((name) => !_mutations.any((mutation) => mutation.name == name))
      .toList();
  if (unknown.isNotEmpty || selectedMutations.isEmpty) {
    stderr.writeln(
      'Unknown or empty mutation selection: ${unknown.join(', ')}',
    );
    exitCode = 64;
    return;
  }

  final packageRoot = Directory.current.absolute;
  final sourcePaths = <String>{
    for (final mutation in selectedMutations) mutation.source,
  };
  final sourceBytes = <String, List<int>>{
    for (final path in sourcePaths)
      path: File('${packageRoot.path}/$path').readAsBytesSync(),
  };
  final scratch = await Directory.systemTemp.createTemp('dt17_hash_mutation_');
  try {
    final scratchPackage = Directory('${scratch.path}/hash-functions');
    await _copyWorkspace(packageRoot, scratch);
    final setup = await _run(
      'dart',
      const ['pub', 'get', '--offline'],
      scratchPackage,
    );
    _requireSuccess('scratch package setup', setup);

    var killed = 0;
    for (final mutation in selectedMutations) {
      for (final entry in sourceBytes.entries) {
        File('${scratchPackage.path}/${entry.key}')
            .writeAsBytesSync(entry.value);
      }
      final mutantFile = File('${scratchPackage.path}/${mutation.source}');
      final original = String.fromCharCodes(sourceBytes[mutation.source]!);
      final matches = _occurrences(original, mutation.before);
      if (matches != 1) {
        throw StateError(
          '${mutation.name}: mutation anchor matched $matches times, expected once',
        );
      }
      final mutant = original.replaceFirst(mutation.before, mutation.after);
      if (mutant == original) {
        throw StateError('${mutation.name}: mutation changed no source bytes');
      }
      mutantFile.writeAsStringSync(mutant, flush: true);

      if (mutation.nodeOnly) {
        final vmResult = await _runTest(mutation, 'vm', scratchPackage);
        _requireSuccess('${mutation.name} VM control', vmResult);
      }
      final targetPlatform = mutation.nodeOnly ? 'node' : 'vm';
      final result = await _runTest(mutation, targetPlatform, scratchPackage);
      _requireAssertionFailure(mutation, targetPlatform, result);
      stdout.writeln(
        'KILLED ${mutation.name} on $targetPlatform by '
        '${mutation.testName}; exit=${result.exitCode}; '
        'production-source-bytes=${mutant.length}',
      );
      killed++;
    }

    if (killed != selectedMutations.length) {
      throw StateError(
        'Killed $killed/${selectedMutations.length} selected source mutants',
      );
    }
    stdout.writeln(
      'Mutation controls: $killed/${selectedMutations.length} killed.',
    );
  } finally {
    await scratch.delete(recursive: true);
  }
}

Future<void> _copyWorkspace(Directory packageRoot, Directory scratch) async {
  final parent = packageRoot.parent;
  await _copyPackage(
    packageRoot,
    Directory('${scratch.path}/hash-functions'),
  );
  await _copySupportPackage(
    Directory('${parent.path}/test-bootstrap'),
    Directory('${scratch.path}/test-bootstrap'),
  );
  await _copySupportPackage(
    Directory('${parent.path}/pbt'),
    Directory('${scratch.path}/pbt'),
  );
}

Future<void> _copySupportPackage(
  Directory source,
  Directory destination,
) async {
  destination.createSync(recursive: true);
  File('${source.path}/pubspec.yaml')
      .copySync('${destination.path}/pubspec.yaml');
  await _copyDirectory(
    Directory('${source.path}/lib'),
    Directory('${destination.path}/lib'),
  );
}

Future<void> _copyPackage(Directory source, Directory destination) async {
  destination.createSync(recursive: true);
  for (final name in ['pubspec.yaml', 'pubspec.lock']) {
    final file = File('${source.path}/$name');
    if (file.existsSync()) {
      file.copySync('${destination.path}/$name');
    }
  }
  for (final directory in ['lib', 'test', 'tool']) {
    await _copyDirectory(
      Directory('${source.path}/$directory'),
      Directory('${destination.path}/$directory'),
    );
  }
  final generatedSnapshot =
      File('${source.path}/.dart_tool/hash_functions_fixture_snapshot.dart');
  final scratchTool = Directory('${destination.path}/.dart_tool')
    ..createSync(recursive: true);
  generatedSnapshot.copySync(
    '${scratchTool.path}/hash_functions_fixture_snapshot.dart',
  );
}

Future<void> _copyDirectory(Directory source, Directory destination) async {
  destination.createSync(recursive: true);
  for (final entity in source.listSync(followLinks: false)) {
    final segments = entity.uri.pathSegments.where((part) => part.isNotEmpty);
    final targetPath = '${destination.path}/${segments.last}';
    if (entity is Directory) {
      await _copyDirectory(entity, Directory(targetPath));
    } else if (entity is File) {
      entity.copySync(targetPath);
    } else {
      throw StateError('Unexpected package entry: ${entity.path}');
    }
  }
}

Future<ProcessResult> _runTest(
  _Mutation mutation,
  String platform,
  Directory scratchPackage,
) async {
  if (platform == 'vm') {
    return _run(
      'dart',
      const ['run', _publicApiTest],
      scratchPackage,
    );
  }
  final compile = await _run(
    'dart',
    const [
      'compile',
      'js',
      '-o',
      '.dart_tool/mutation_node_test.js',
      _publicApiTest,
    ],
    scratchPackage,
  );
  _requireSuccess('${mutation.name} Node compile', compile);
  return _run(
    'node',
    const ['.dart_tool/mutation_node_test.js'],
    scratchPackage,
  );
}

Future<ProcessResult> _run(
  String executable,
  List<String> arguments,
  Directory workingDirectory,
) =>
    Process.run(
      executable == 'dart' ? Platform.resolvedExecutable : executable,
      arguments,
      workingDirectory: workingDirectory.path,
    );

void _requireSuccess(String label, ProcessResult result) {
  if (result.exitCode != 0) {
    throw StateError(
      '$label failed during setup/runtime (exit ${result.exitCode}):\n'
      '${result.stdout}\n${result.stderr}',
    );
  }
}

void _requireAssertionFailure(
  _Mutation mutation,
  String platform,
  ProcessResult result,
) {
  final output = '${result.stdout}\n${result.stderr}';
  if (result.exitCode == 0) {
    throw StateError('${mutation.name} survived its $platform test');
  }
  if (!output.contains('not ok ') ||
      !output.contains(mutation.testName) ||
      !output.contains('AssertionError:')) {
    throw StateError(
      '${mutation.name} failed before the intended assertion; setup failures '
      'do not count as kills:\n$output',
    );
  }
}

int _occurrences(String source, String needle) {
  var count = 0;
  var offset = 0;
  while (true) {
    final found = source.indexOf(needle, offset);
    if (found < 0) return count;
    count++;
    offset = found + needle.length;
  }
}

class _Mutation {
  const _Mutation({
    required this.name,
    required this.source,
    required this.before,
    required this.after,
    required this.testName,
    this.nodeOnly = false,
  });

  final String name;
  final String source;
  final String before;
  final String after;
  final String testName;
  final bool nodeOnly;
}
