import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_compiler_source_map/compiler_source_map.dart';
import 'package:test/test.dart';

const int _maxCorpusBytes = 1048576;
const int _readChunkBytes = 16384;
const String _corpusPath =
    '../../../specs/fixtures/compiler-source-map-v1/cases.json';

Map<String, Object?> _loadCorpus(String path) {
  final raf = File(path).openSync();
  try {
    final builder = BytesBuilder(copy: false);
    var total = 0;
    while (true) {
      final chunk = raf.readSync(_readChunkBytes);
      if (chunk.isEmpty) break;
      total += chunk.length;
      if (total > _maxCorpusBytes) {
        throw StateError('Corpus exceeded bounded read limit.');
      }
      builder.add(chunk);
    }
    return jsonDecode(utf8.decode(builder.toBytes())) as Map<String, Object?>;
  } finally {
    raf.closeSync();
  }
}

SourcePosition _parsePos(Object? raw) {
  final map = raw! as Map<String, Object?>;
  return SourcePosition(
    file: map['file']! as String,
    line: map['line']! as int,
    column: map['column']! as int,
    length: map['length']! as int,
  );
}

List<int> _toIntList(Object? raw) =>
    (raw! as List<Object?>).map((e) => e! as int).toList();

SourceToAst _buildSourceToAst(Object? raw) {
  final seg = SourceToAst();
  if (raw == null) return seg;
  for (final item in raw as List<Object?>) {
    final map = item! as Map<String, Object?>;
    seg.add(_parsePos(map['pos']), map['ast_node_id']! as int);
  }
  return seg;
}

AstToIr _buildAstToIr(Object? raw) {
  final seg = AstToIr();
  if (raw == null) return seg;
  for (final item in raw as List<Object?>) {
    final map = item! as Map<String, Object?>;
    seg.add(map['ast_node_id']! as int, _toIntList(map['ir_ids']));
  }
  return seg;
}

IrToIr _buildIrToIr(Map<String, Object?> map) {
  final seg = IrToIr(map['pass_name']! as String);
  for (final item in map['mappings']! as List<Object?>) {
    final m = item! as Map<String, Object?>;
    seg.addMapping(m['original_id']! as int, _toIntList(m['new_ids']));
  }
  for (final deleted in map['deletions']! as List<Object?>) {
    seg.addDeletion(deleted! as int);
  }
  return seg;
}

IrToMachineCode _buildIrToMc(Object? raw) {
  final seg = IrToMachineCode();
  if (raw == null) return seg;
  for (final item in raw as List<Object?>) {
    final m = item! as Map<String, Object?>;
    seg.add(
      m['ir_id']! as int,
      m['mc_offset']! as int,
      m['mc_length']! as int,
    );
  }
  return seg;
}

void main() {
  final corpus = _loadCorpus(_corpusPath);
  final cases = (corpus['cases']! as List<Object?>)
      .map((entry) => entry! as Map<String, Object?>)
      .toList();

  test('compiler-source-map-v1 corpus contains at least 30 vectors', () {
    expect(corpus['version'], equals(1));
    expect(cases.length, greaterThanOrEqualTo(30));
  });

  for (final vector in cases) {
    final id = vector['id']! as String;
    final op = vector['operation']! as String;
    final outcome = vector['outcome']! as String;

    test('conformance[$id]', () {
      if (outcome == 'error') {
        final expectedKind = vector['error_kind']! as String;
        void run() {
          switch (op) {
            case 'validate_position':
              _parsePos(vector['position']);
              break;
            case 'validate_pass_name':
              IrToIr(vector['pass_name']! as String);
              break;
            case 'validate_ir_span':
              IrToMachineCode().add(
                vector['query_id']! as int,
                vector['mc_offset']! as int,
                vector['mc_length']! as int,
              );
              break;
            case 'ir_to_ir_conflict':
              final pass = IrToIr(vector['pass_name']! as String);
              final oid = vector['query_id']! as int;
              if (vector['conflict_order'] == 'map_then_delete') {
                pass.addMapping(oid, const <int>[1]);
                pass.addDeletion(oid);
              } else {
                pass.addDeletion(oid);
                pass.addMapping(oid, const <int>[1]);
              }
              break;
            default:
              fail('Unexpected error operation: $op');
          }
        }

        expect(
          run,
          throwsA(
            isA<CompilerSourceMapException>().having(
              (e) => e.kind.name,
              'kind',
              expectedKind,
            ),
          ),
        );
        return;
      }

      switch (op) {
        case 'format_position':
          expect(
            _parsePos(vector['position']).toString(),
            equals(vector['expected']),
          );
          break;
        case 'source_to_ast_lookup':
          final seg = _buildSourceToAst(vector['source_to_ast']);
          final actual = seg.lookupByNodeId(vector['query_id']! as int);
          expect(
            actual,
            vector['expected'] == null
                ? isNull
                : equals(_parsePos(vector['expected'])),
          );
          break;
        case 'ast_to_ir_lookup_ast':
          final seg = _buildAstToIr(vector['ast_to_ir']);
          final actual = seg.lookupByAstNodeId(vector['query_id']! as int);
          expect(
            actual,
            vector['expected'] == null
                ? isNull
                : equals(_toIntList(vector['expected'])),
          );
          break;
        case 'ast_to_ir_lookup_ir':
          final seg = _buildAstToIr(vector['ast_to_ir']);
          expect(
            seg.lookupByIrId(vector['query_id']! as int),
            equals(vector['expected']),
          );
          break;
        case 'ir_to_ir_lookup_original':
          final passes = (vector['ir_to_ir']! as List<Object?>)
              .map((e) => _buildIrToIr(e! as Map<String, Object?>))
              .toList();
          final actual =
              passes.first.lookupByOriginalId(vector['query_id']! as int);
          expect(
            actual,
            vector['expected'] == null
                ? isNull
                : equals(_toIntList(vector['expected'])),
          );
          break;
        case 'ir_to_ir_lookup_new':
          final passes = (vector['ir_to_ir']! as List<Object?>)
              .map((e) => _buildIrToIr(e! as Map<String, Object?>))
              .toList();
          expect(
            passes.first.lookupByNewId(vector['query_id']! as int),
            equals(vector['expected']),
          );
          break;
        case 'ir_to_mc_lookup_ir':
          final seg = _buildIrToMc(vector['ir_to_mc']);
          final actual = seg.lookupByIrId(vector['query_id']! as int);
          final exp = vector['expected'] as Map<String, Object?>?;
          expect(
            actual,
            exp == null
                ? isNull
                : equals(
                    IrToMachineCodeSpan(
                      mcOffset: exp['mc_offset']! as int,
                      mcLength: exp['mc_length']! as int,
                    ),
                  ),
          );
          break;
        case 'ir_to_mc_lookup_offset':
          final seg = _buildIrToMc(vector['ir_to_mc']);
          expect(
            seg.lookupByMcOffset(vector['query_offset']! as int),
            equals(vector['expected']),
          );
          break;
        case 'chain_source_to_mc':
          final hasMc = vector['has_ir_to_mc'] as bool? ?? false;
          final chain = SourceMapChain(
            sourceToAst: _buildSourceToAst(vector['source_to_ast']),
            astToIr: _buildAstToIr(vector['ast_to_ir']),
            irToMachineCode: hasMc ? _buildIrToMc(vector['ir_to_mc']) : null,
          );
          for (final p in vector['ir_to_ir']! as List<Object?>) {
            chain.addOptimizerPass(_buildIrToIr(p! as Map<String, Object?>));
          }
          final actual = chain.sourceToMc(_parsePos(vector['position']));
          if (vector['expected'] == null) {
            expect(actual, isNull);
          } else {
            final expectedEntries =
                (vector['expected']! as List<Object?>).map((e) {
              final m = e! as Map<String, Object?>;
              return IrToMachineCodeEntry(
                irId: m['ir_id']! as int,
                mcOffset: m['mc_offset']! as int,
                mcLength: m['mc_length']! as int,
              );
            }).toList();
            expect(actual, equals(expectedEntries));
          }
          break;
        case 'chain_mc_to_source':
          final hasMc = vector['has_ir_to_mc'] as bool? ?? false;
          final chain = SourceMapChain(
            sourceToAst: _buildSourceToAst(vector['source_to_ast']),
            astToIr: _buildAstToIr(vector['ast_to_ir']),
            irToMachineCode: hasMc ? _buildIrToMc(vector['ir_to_mc']) : null,
          );
          for (final p in vector['ir_to_ir']! as List<Object?>) {
            chain.addOptimizerPass(_buildIrToIr(p! as Map<String, Object?>));
          }
          final actual = chain.mcToSource(vector['query_offset']! as int);
          expect(
            actual,
            vector['expected'] == null
                ? isNull
                : equals(_parsePos(vector['expected'])),
          );
          break;
        default:
          fail('Unsupported operation: $op');
      }
    });
  }
}
