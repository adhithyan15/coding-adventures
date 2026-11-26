/// The top of the AST: [Program], [ProgramItem], [SourceType], and
/// the [CvId] alias.
///
/// Ownership: as in `expression.dart` — fields are final but
/// component lists stay growable; never mutate them after
/// construction (see the module docs there for why).
library;

import 'dart:convert';

import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';

import 'declaration.dart' show Declaration;
import 'equality.dart';
import 'expression.dart';
import 'statement.dart' show Statement;

/// A correlation-vector identifier. Aliased to `String` for v1 to
/// match the current `correlation-vector` representation. Every field
/// is typed [CvId], not `String`, so a future newtype migration is
/// churn-free.
typedef CvId = String;

/// Whether a [Program] was parsed as a script or a module. Top-level
/// scoping rules differ between the two.
enum SourceType {
  script('Script'),
  module('Module');

  const SourceType(this.wire);

  /// The ESTree wire string (variant name).
  final String wire;

  static SourceType fromWire(String wire) {
    for (final s in SourceType.values) {
      if (s.wire == wire) return s;
    }
    throw AstFormatException('unknown SourceType: $wire');
  }
}

/// The top of the AST. Every compile produces exactly one [Program]:
/// the ES version that produced the tree, the script/module
/// discriminator, an optional CV id, and the body.
///
/// Per CLOC02 the `version` is recorded *only here* — individual
/// nodes never carry one.
final class Program {
  const Program(
      {this.cv,
      required this.version,
      required this.sourceType,
      this.body = const []});

  /// Optional CV identifier for this program.
  final CvId? cv;

  /// The ECMAScript edition the parser used. Serializes as the
  /// canonical version string via [EsVersion.asStr].
  final EsVersion version;

  /// Script or module.
  final SourceType sourceType;

  /// Top-level program items.
  final List<ProgramItem> body;

  /// Construct a traced `Program` — `cv` is non-null.
  factory Program.traced(CvId cv, EsVersion version, SourceType sourceType) =>
      Program(cv: cv, version: version, sourceType: sourceType);

  /// Construct an untraced `Program` — `cv` is null. For synthetic
  /// test programs, tools that emit no source map, and consumers
  /// producing their own debugger metadata.
  factory Program.untraced(EsVersion version, SourceType sourceType) =>
      Program(version: version, sourceType: sourceType);

  /// Copy with a replaced body (builder-style for fixtures).
  Program withBody(List<ProgramItem> body) =>
      Program(cv: cv, version: version, sourceType: sourceType, body: body);

  bool eqIgnoringCv(Program other) =>
      other.version == version &&
      other.sourceType == sourceType &&
      eqList(body, other.body, (a, b) => a.eqIgnoringCv(b));

  @override
  bool operator ==(Object other) =>
      other is Program &&
      other.cv == cv &&
      other.version == version &&
      other.sourceType == sourceType &&
      _listsEqual(other.body, body);

  @override
  int get hashCode =>
      Object.hash(cv, version, sourceType, Object.hashAll(body));

  @override
  String toString() => 'Program()';

  Map<String, Object?> toJson() => {
        if (cv != null) 'cv': cv,
        'version': version.asStr(),
        'sourceType': sourceType.wire,
        'body': [for (final i in body) i.toJson()],
      };

  /// `jsonEncode(toJson())`, mirroring `serde_json::to_string`.
  String toJsonString() => jsonEncode(toJson());

  factory Program.fromJson(Map<String, Object?> json, [int depth = 0]) {
    final b = json['body'];
    // Missing body defaults to empty (serde `default`); a present
    // non-array is malformed.
    final List<ProgramItem> items;
    if (b == null && !json.containsKey('body')) {
      items = const [];
    } else if (b is List) {
      items = [for (final e in b) ProgramItem.fromJson(e, depth)];
    } else {
      throw AstFormatException(
          'expected array body in Program, got \${describeJson(b)}');
    }
    // Unknown versions surface as AstFormatException (not the tokens
    // lane's UnknownEsVersion) so every fromJson failure shares one
    // catchable type, mirroring serde's single error type.
    late final EsVersion version;
    try {
      version = EsVersion.parse(reqString(json, 'version', 'Program'));
    } on UnknownEsVersion catch (e) {
      throw AstFormatException(e.message);
    }
    return Program(
      cv: optCv(json),
      version: version,
      sourceType: SourceType.fromWire(reqString(json, 'sourceType', 'Program')),
      body: items,
    );
  }

  /// `Program.fromJson(jsonDecode(s))`, mirroring
  /// `serde_json::from_str`.
  static Program fromJsonString(String s) =>
      Program.fromJson(asObject(jsonDecode(s), 'Program'));
}

/// A top-level item in a [Program]'s body — either a statement or a
/// declaration. Untagged on the wire: a declaration tag routes to
/// [Declaration], anything else to [Statement].
sealed class ProgramItem {
  const ProgramItem();

  bool eqIgnoringCv(ProgramItem other);

  Map<String, Object?> toJson();

  factory ProgramItem.fromJson(Object? json, [int depth = 0]) {
    depth = nestDepth(depth);
    final map = asObject(json, 'ProgramItem');
    final type = reqString(map, 'type', 'ProgramItem');
    // Declaration tags route to Declaration; everything else is a
    // Statement. Serde tries Statement first, but the tag sets are
    // disjoint so the verdict agrees on every input.
    switch (type) {
      case 'VariableDeclaration':
      case 'FunctionDeclaration':
      case 'ClassDeclaration':
      case 'ImportDeclaration':
      case 'ExportNamedDeclaration':
      case 'ExportDefaultDeclaration':
      case 'ExportAllDeclaration':
        return DeclarationItem(Declaration.fromJson(map, depth));
      default:
        return StatementItem(Statement.fromJson(map, depth));
    }
  }
}

/// A statement program item.
final class StatementItem extends ProgramItem {
  const StatementItem(this.statement);

  final Statement statement;

  @override
  bool eqIgnoringCv(ProgramItem other) =>
      other is StatementItem && statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is StatementItem && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'StatementItem($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

/// A declaration program item.
final class DeclarationItem extends ProgramItem {
  const DeclarationItem(this.declaration);

  final Declaration declaration;

  @override
  bool eqIgnoringCv(ProgramItem other) =>
      other is DeclarationItem && declaration.eqIgnoringCv(other.declaration);

  @override
  bool operator ==(Object other) =>
      other is DeclarationItem && other.declaration == declaration;

  @override
  int get hashCode => declaration.hashCode;

  @override
  String toString() => 'DeclarationItem($declaration)';

  @override
  Map<String, Object?> toJson() => declaration.toJson();
}

bool _listsEqual<T>(List<T> a, List<T> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}
