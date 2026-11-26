/// ESTree-compatible declaration nodes: the [Declaration] tagged
/// union, variable/function/class/import/export payloads, and
/// parameter/binding helpers.
///
/// Ownership: as in `expression.dart` — fields are final but
/// component lists stay growable; never mutate them after
/// construction (see the module docs there for why).
library;

import 'equality.dart';
import 'expression.dart';
import 'program.dart' show CvId;
import 'statement.dart' show BlockStatement;

/// Tagged union of every declaration variant. JSON wire format is
/// `{"type": "<Variant>", ...}` per ESTree.
sealed class Declaration {
  const Declaration();

  bool eqIgnoringCv(Declaration other);

  Map<String, Object?> toJson();

  factory Declaration.fromJson(Object? json, [int depth = 0]) {
    depth = nestDepth(depth);
    final map = asObject(json, 'Declaration');
    final type = reqString(map, 'type', 'Declaration');
    switch (type) {
      case 'VariableDeclaration':
        return VariableDeclaration.fromJson(map, depth);
      case 'FunctionDeclaration':
        return FunctionDeclaration.fromJson(map, depth);
      case 'ClassDeclaration':
        return ClassDeclaration.fromJson(map, depth);
      case 'ImportDeclaration':
        return ImportDeclaration.fromJson(map, depth);
      case 'ExportNamedDeclaration':
        return ExportNamedDeclaration.fromJson(map, depth);
      case 'ExportDefaultDeclaration':
        return ExportDefaultDeclaration.fromJson(map, depth);
      case 'ExportAllDeclaration':
        return ExportAllDeclaration.fromJson(map, depth);
      default:
        throw AstFormatException(
            'unknown Declaration type: ${describeJson(type)}');
    }
  }

  /// Convenience constructor for an [ImportDeclaration].
  static Declaration importDeclaration(ImportDeclaration d) => d;

  /// Convenience constructor for an [ExportNamedDeclaration].
  static Declaration exportNamedDeclaration(ExportNamedDeclaration d) => d;

  /// Convenience constructor for an [ExportDefaultDeclaration].
  static Declaration exportDefaultDeclaration(ExportDefaultDeclaration d) => d;

  /// Convenience constructor for an [ExportAllDeclaration].
  static Declaration exportAllDeclaration(ExportAllDeclaration d) => d;
}

/// `var x = 1, y = 2;`, `let i = 0;`, `const PI = 3.14;`.
final class VariableDeclaration extends Declaration {
  const VariableDeclaration(
      {this.cv, required this.kind, this.declarations = const []});

  final CvId? cv;
  final VarKind kind;
  final List<VariableDeclarator> declarations;

  @override
  bool eqIgnoringCv(Declaration other) =>
      other is VariableDeclaration &&
      other.kind == kind &&
      eqList(declarations, other.declarations, (a, b) => a.eqIgnoringCv(b));

  @override
  bool operator ==(Object other) =>
      other is VariableDeclaration &&
      other.cv == cv &&
      other.kind == kind &&
      _listsEqual(other.declarations, declarations);

  @override
  int get hashCode => Object.hash(cv, kind, Object.hashAll(declarations));

  @override
  String toString() => 'VariableDeclaration()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'VariableDeclaration',
        if (cv != null) 'cv': cv,
        'kind': kind.wire,
        'declarations': [for (final d in declarations) d.toJson()],
      };

  factory VariableDeclaration.fromJson(Map<String, Object?> json,
      [int depth = 0]) {
    final d = json['declarations'];
    if (d is! List) {
      throw AstFormatException(
          'expected array declarations in VariableDeclaration, got \${describeJson(d)}');
    }
    return VariableDeclaration(
      cv: optCv(json),
      kind: VarKind.fromWire(reqString(json, 'kind', 'VariableDeclaration')),
      declarations: [
        for (final e in d)
          VariableDeclarator.fromJson(asObject(e, 'VariableDeclarator'), depth)
      ],
    );
  }
}

/// Which declaration keyword introduced this binding.
enum VarKind {
  var_('var'),
  let('let'),
  const_('const');

  const VarKind(this.wire);

  /// The ESTree wire string (lowercase).
  final String wire;

  static VarKind fromWire(String wire) {
    for (final k in VarKind.values) {
      if (k.wire == wire) return k;
    }
    throw AstFormatException('unknown VarKind: $wire');
  }
}

/// One `name = expr` pair in a [VariableDeclaration]. Carries its own
/// `"type": "VariableDeclarator"` tag; `init` is absent for `let x;`.
final class VariableDeclarator {
  const VariableDeclarator({this.cv, required this.id, this.init});

  final CvId? cv;
  final BindingTarget id;
  final Expression? init;

  bool eqIgnoringCv(VariableDeclarator other) =>
      id.eqIgnoringCv(other.id) && eqOptExpression(init, other.init);

  @override
  bool operator ==(Object other) =>
      other is VariableDeclarator &&
      other.cv == cv &&
      other.id == id &&
      other.init == init;

  @override
  int get hashCode => Object.hash(cv, id, init);

  @override
  String toString() => 'VariableDeclarator()';

  Map<String, Object?> toJson() => {
        'type': 'VariableDeclarator',
        if (cv != null) 'cv': cv,
        'id': id.toJson(),
        if (init != null) 'init': init!.toJson(),
      };

  factory VariableDeclarator.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      VariableDeclarator(
        cv: optCv(json),
        id: BindingTarget.fromJson(reqField(json, 'id'), depth),
        init: optExpr(json, 'init', depth),
      );
}

/// The bound side of a declaration — `let X = init`. Identifier in
/// Phase 1; destructuring patterns land in Phase 3. Single-variant
/// untagged enum: the wire is the inner node directly.
sealed class BindingTarget {
  const BindingTarget();

  bool eqIgnoringCv(BindingTarget other);

  Map<String, Object?> toJson();

  factory BindingTarget.fromJson(Object? json, [int depth = 0]) =>
      IdentifierBinding(
          Identifier.fromJson(asObject(json, 'BindingTarget'), depth));
}

/// An identifier binding target.
final class IdentifierBinding extends BindingTarget {
  const IdentifierBinding(this.identifier);

  final Identifier identifier;

  @override
  bool eqIgnoringCv(BindingTarget other) =>
      other is IdentifierBinding && identifier.eqIgnoringCv(other.identifier);

  @override
  bool operator ==(Object other) =>
      other is IdentifierBinding && other.identifier == identifier;

  @override
  int get hashCode => identifier.hashCode;

  @override
  String toString() => 'IdentifierBinding($identifier)';

  @override
  Map<String, Object?> toJson() {
    final json = identifier.toJson();
    json.remove('type');
    return json;
  }
}

/// `function name(p1, p2) { body }`. `isAsync` serializes as `"async"`.
final class FunctionDeclaration extends Declaration {
  const FunctionDeclaration(
      {this.cv,
      required this.id,
      this.params = const [],
      required this.body,
      required this.generator,
      required this.isAsync});

  final CvId? cv;
  final Identifier id;
  final List<FunctionParam> params;
  final BlockStatement body;
  final bool generator;
  final bool isAsync;

  @override
  bool eqIgnoringCv(Declaration other) =>
      other is FunctionDeclaration &&
      id.eqIgnoringCv(other.id) &&
      eqList(params, other.params, (a, b) => a.eqIgnoringCv(b)) &&
      body.eqIgnoringCv(other.body) &&
      other.generator == generator &&
      other.isAsync == isAsync;

  @override
  bool operator ==(Object other) =>
      other is FunctionDeclaration &&
      other.cv == cv &&
      other.id == id &&
      _listsEqual(other.params, params) &&
      other.body == body &&
      other.generator == generator &&
      other.isAsync == isAsync;

  @override
  int get hashCode =>
      Object.hash(cv, id, Object.hashAll(params), body, generator, isAsync);

  @override
  String toString() => 'FunctionDeclaration()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'FunctionDeclaration',
        if (cv != null) 'cv': cv,
        'id': id.toJson()..remove('type'),
        'params': [for (final p in params) p.toJson()],
        'body': body.toJson()..remove('type'),
        'generator': generator,
        'async': isAsync,
      };

  factory FunctionDeclaration.fromJson(Map<String, Object?> json,
      [int depth = 0]) {
    final p = json['params'];
    if (p is! List) {
      throw AstFormatException(
          'expected array params in FunctionDeclaration, got \${describeJson(p)}');
    }
    return FunctionDeclaration(
      cv: optCv(json),
      id: Identifier.fromJson(
          asObject(reqField(json, 'id'), 'FunctionDeclaration.id'), depth),
      params: [for (final e in p) FunctionParam.fromJson(e, depth)],
      body: BlockStatement.fromJson(
          asObject(reqField(json, 'body'), 'FunctionDeclaration.body'), depth),
      generator: reqBool(json, 'generator', 'FunctionDeclaration'),
      isAsync: reqBool(json, 'async', 'FunctionDeclaration'),
    );
  }
}

/// A rest parameter — the trailing `...name`. The `argument` field
/// (vs `name`) is what distinguishes it in the untagged
/// [FunctionParam].
final class RestElement {
  const RestElement({this.cv, required this.argument});

  final CvId? cv;
  final Identifier argument;

  bool eqIgnoringCv(RestElement other) => argument.eqIgnoringCv(other.argument);

  @override
  bool operator ==(Object other) =>
      other is RestElement && other.cv == cv && other.argument == argument;

  @override
  int get hashCode => Object.hash(cv, argument);

  @override
  String toString() => 'RestElement()';

  Map<String, Object?> toJson() => {
        if (cv != null) 'cv': cv,
        'argument': argument.toJson()..remove('type'),
      };

  factory RestElement.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      RestElement(
        cv: optCv(json),
        argument: Identifier.fromJson(
            asObject(reqField(json, 'argument'), 'RestElement.argument'),
            depth),
      );
}

/// A default parameter — `name = expr`. The `left` + `right` shape
/// distinguishes it in the untagged [FunctionParam].
final class AssignmentPattern {
  const AssignmentPattern({this.cv, required this.left, required this.right});

  final CvId? cv;
  final Identifier left;
  final Expression right;

  bool eqIgnoringCv(AssignmentPattern other) =>
      left.eqIgnoringCv(other.left) && right.eqIgnoringCv(other.right);

  @override
  bool operator ==(Object other) =>
      other is AssignmentPattern &&
      other.cv == cv &&
      other.left == left &&
      other.right == right;

  @override
  int get hashCode => Object.hash(cv, left, right);

  @override
  String toString() => 'AssignmentPattern()';

  Map<String, Object?> toJson() => {
        if (cv != null) 'cv': cv,
        'left': left.toJson()..remove('type'),
        'right': right.toJson(),
      };

  factory AssignmentPattern.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      AssignmentPattern(
        cv: optCv(json),
        left: Identifier.fromJson(
            asObject(reqField(json, 'left'), 'AssignmentPattern.left'), depth),
        right: reqExpr(json, 'right', 'AssignmentPattern', depth),
      );
}

/// One parameter: an [Identifier], a trailing [RestElement], or a
/// default-valued [AssignmentPattern]. Untagged: distinguished by
/// shape (`name` vs `argument` vs `left`+`right`), tried in that
/// order.
sealed class FunctionParam {
  const FunctionParam();

  bool eqIgnoringCv(FunctionParam other);

  Map<String, Object?> toJson();

  /// The single [Identifier] this parameter binds.
  Identifier get bindingIdentifier {
    final self = this;
    if (self is IdentifierParam) return self.identifier;
    if (self is RestParam) return self.rest.argument;
    return (self as AssignmentParam).pattern.left;
  }

  /// The default-value expression for an [AssignmentParam], else null.
  ///
  /// (The reference also offers `binding_identifier_mut` /
  /// `default_value_mut`; Dart node fields are final, so passes
  /// rebuild instead — see invariant 3.)
  Expression? get defaultValue {
    final self = this;
    if (self is AssignmentParam) return self.pattern.right;
    return null;
  }

  factory FunctionParam.fromJson(Object? json, [int depth = 0]) {
    final map = asObject(json, 'FunctionParam');
    // Order mirrors serde's untagged try-order.
    if (map.containsKey('name')) {
      return IdentifierParam(Identifier.fromJson(map, depth));
    }
    if (map.containsKey('argument')) {
      return RestParam(RestElement.fromJson(map, depth));
    }
    return AssignmentParam(AssignmentPattern.fromJson(map, depth));
  }
}

/// A plain identifier parameter.
final class IdentifierParam extends FunctionParam {
  const IdentifierParam(this.identifier);

  final Identifier identifier;

  @override
  bool eqIgnoringCv(FunctionParam other) =>
      other is IdentifierParam && identifier.eqIgnoringCv(other.identifier);

  @override
  bool operator ==(Object other) =>
      other is IdentifierParam && other.identifier == identifier;

  @override
  int get hashCode => identifier.hashCode;

  @override
  String toString() => 'IdentifierParam($identifier)';

  @override
  Map<String, Object?> toJson() {
    final json = identifier.toJson();
    json.remove('type');
    return json;
  }
}

/// A rest parameter.
final class RestParam extends FunctionParam {
  const RestParam(this.rest);

  final RestElement rest;

  @override
  bool eqIgnoringCv(FunctionParam other) =>
      other is RestParam && rest.eqIgnoringCv(other.rest);

  @override
  bool operator ==(Object other) => other is RestParam && other.rest == rest;

  @override
  int get hashCode => rest.hashCode;

  @override
  String toString() => 'RestParam($rest)';

  @override
  Map<String, Object?> toJson() => rest.toJson();
}

/// A default-valued parameter.
final class AssignmentParam extends FunctionParam {
  const AssignmentParam(this.pattern);

  final AssignmentPattern pattern;

  @override
  bool eqIgnoringCv(FunctionParam other) =>
      other is AssignmentParam && pattern.eqIgnoringCv(other.pattern);

  @override
  bool operator ==(Object other) =>
      other is AssignmentParam && other.pattern == pattern;

  @override
  int get hashCode => pattern.hashCode;

  @override
  String toString() => 'AssignmentParam($pattern)';

  @override
  Map<String, Object?> toJson() => pattern.toJson();
}

/// `class C { … }` in statement position. Binds `C` (unlike
/// [ClassExpression], `id` is required).
final class ClassDeclaration extends Declaration {
  const ClassDeclaration(
      {this.cv, required this.id, this.superClass, this.body = const []});

  final CvId? cv;
  final Identifier id;
  final Expression? superClass;
  final List<ClassMember> body;

  @override
  bool eqIgnoringCv(Declaration other) =>
      other is ClassDeclaration &&
      id.eqIgnoringCv(other.id) &&
      eqOptExpression(superClass, other.superClass) &&
      eqList(body, other.body, (a, b) => a.eqIgnoringCv(b));

  @override
  bool operator ==(Object other) =>
      other is ClassDeclaration &&
      other.cv == cv &&
      other.id == id &&
      other.superClass == superClass &&
      _listsEqual(other.body, body);

  @override
  int get hashCode => Object.hash(cv, id, superClass, Object.hashAll(body));

  @override
  String toString() => 'ClassDeclaration()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'ClassDeclaration',
        if (cv != null) 'cv': cv,
        'id': id.toJson()..remove('type'),
        if (superClass != null) 'superClass': superClass!.toJson(),
        'body': [for (final m in body) m.toJson()],
      };

  factory ClassDeclaration.fromJson(Map<String, Object?> json,
      [int depth = 0]) {
    final b = json['body'];
    if (b is! List) {
      throw AstFormatException(
          'expected array body in ClassDeclaration, got \${describeJson(b)}');
    }
    return ClassDeclaration(
      cv: optCv(json),
      id: Identifier.fromJson(
          asObject(reqField(json, 'id'), 'ClassDeclaration.id'), depth),
      superClass: json.containsKey('superClass') && json['superClass'] != null
          ? Expression.fromJson(json['superClass'], depth)
          : null,
      body: [for (final e in b) ClassMember.fromJson(e, depth)],
    );
  }
}

/// `import x from "y"` / `import {…} from "y"` / `import * as ns` /
/// `import "y"`. Empty `specifiers` means side-effect import.
final class ImportDeclaration extends Declaration {
  const ImportDeclaration(
      {this.cv, this.specifiers = const [], required this.source});

  final CvId? cv;
  final List<ImportSpecifier> specifiers;
  final StringLiteral source;

  @override
  bool eqIgnoringCv(Declaration other) =>
      other is ImportDeclaration &&
      eqList(specifiers, other.specifiers, (a, b) => a.eqIgnoringCv(b)) &&
      source.eqIgnoringCv(other.source);

  @override
  bool operator ==(Object other) =>
      other is ImportDeclaration &&
      other.cv == cv &&
      _listsEqual(other.specifiers, specifiers) &&
      other.source == source;

  @override
  int get hashCode => Object.hash(cv, Object.hashAll(specifiers), source);

  @override
  String toString() => 'ImportDeclaration()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'ImportDeclaration',
        if (cv != null) 'cv': cv,
        'specifiers': [for (final s in specifiers) s.toJson()],
        'source': source.toJson()..remove('type'),
      };

  factory ImportDeclaration.fromJson(Map<String, Object?> json,
      [int depth = 0]) {
    final s = json['specifiers'];
    if (s is! List) {
      throw AstFormatException(
          'expected array specifiers in ImportDeclaration, got \${describeJson(s)}');
    }
    return ImportDeclaration(
      cv: optCv(json),
      specifiers: [for (final e in s) ImportSpecifier.fromJson(e, depth)],
      source: StringLiteral.fromJson(
          asObject(reqField(json, 'source'), 'ImportDeclaration.source'),
          depth),
    );
  }
}

/// One binding of an [ImportDeclaration]. Tagged
/// (`ImportDefaultSpecifier` / `ImportNamespaceSpecifier` /
/// `ImportSpecifier`) on the wire.
sealed class ImportSpecifier {
  const ImportSpecifier();

  bool eqIgnoringCv(ImportSpecifier other);

  Map<String, Object?> toJson();

  factory ImportSpecifier.fromJson(Object? json, [int depth = 0]) {
    final map = asObject(json, 'ImportSpecifier');
    final type = reqString(map, 'type', 'ImportSpecifier');
    switch (type) {
      case 'ImportDefaultSpecifier':
        return DefaultImport(Identifier.fromJson(
            asObject(reqField(map, 'local'), 'DefaultImport.local'), depth));
      case 'ImportNamespaceSpecifier':
        return NamespaceImport(Identifier.fromJson(
            asObject(reqField(map, 'local'), 'NamespaceImport.local'), depth));
      case 'ImportSpecifier':
        return NamedImport(
          imported: Identifier.fromJson(
              asObject(reqField(map, 'imported'), 'NamedImport.imported'),
              depth),
          local: Identifier.fromJson(
              asObject(reqField(map, 'local'), 'NamedImport.local'), depth),
        );
      default:
        throw AstFormatException(
            'unknown ImportSpecifier type: ${describeJson(type)}');
    }
  }
}

/// `import x from "y"` — the default export bound to local `x`.
final class DefaultImport extends ImportSpecifier {
  const DefaultImport(this.local);

  final Identifier local;

  @override
  bool eqIgnoringCv(ImportSpecifier other) =>
      other is DefaultImport && local.eqIgnoringCv(other.local);

  @override
  bool operator ==(Object other) =>
      other is DefaultImport && other.local == local;

  @override
  int get hashCode => local.hashCode;

  @override
  String toString() => 'DefaultImport($local)';

  @override
  Map<String, Object?> toJson() => {
        'type': 'ImportDefaultSpecifier',
        'local': local.toJson()..remove('type'),
      };
}

/// `import * as ns from "y"`.
final class NamespaceImport extends ImportSpecifier {
  const NamespaceImport(this.local);

  final Identifier local;

  @override
  bool eqIgnoringCv(ImportSpecifier other) =>
      other is NamespaceImport && local.eqIgnoringCv(other.local);

  @override
  bool operator ==(Object other) =>
      other is NamespaceImport && other.local == local;

  @override
  int get hashCode => local.hashCode;

  @override
  String toString() => 'NamespaceImport($local)';

  @override
  Map<String, Object?> toJson() => {
        'type': 'ImportNamespaceSpecifier',
        'local': local.toJson()..remove('type'),
      };
}

/// `import { a }` / `import { a as c }`. `imported` is the foreign
/// name; `local` the module binding.
final class NamedImport extends ImportSpecifier {
  const NamedImport({required this.imported, required this.local});

  final Identifier imported;
  final Identifier local;

  @override
  bool eqIgnoringCv(ImportSpecifier other) =>
      other is NamedImport &&
      imported.eqIgnoringCv(other.imported) &&
      local.eqIgnoringCv(other.local);

  @override
  bool operator ==(Object other) =>
      other is NamedImport &&
      other.imported == imported &&
      other.local == local;

  @override
  int get hashCode => Object.hash(imported, local);

  @override
  String toString() => 'NamedImport()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'ImportSpecifier',
        'imported': imported.toJson()..remove('type'),
        'local': local.toJson()..remove('type'),
      };
}

/// `export …` — declaration, specifier list, and/or re-export source
/// in the three documented shapes.
final class ExportNamedDeclaration extends Declaration {
  const ExportNamedDeclaration(
      {this.cv, this.declaration, this.specifiers = const [], this.source});

  final CvId? cv;
  final Declaration? declaration;
  final List<ExportSpecifier> specifiers;
  final StringLiteral? source;

  @override
  bool eqIgnoringCv(Declaration other) =>
      other is ExportNamedDeclaration &&
      eqOpt(declaration, other.declaration, (a, b) => a.eqIgnoringCv(b)) &&
      eqList(specifiers, other.specifiers, (a, b) => a.eqIgnoringCv(b)) &&
      eqOpt(source, other.source, (a, b) => a.eqIgnoringCv(b));

  @override
  bool operator ==(Object other) =>
      other is ExportNamedDeclaration &&
      other.cv == cv &&
      other.declaration == declaration &&
      _listsEqual(other.specifiers, specifiers) &&
      other.source == source;

  @override
  int get hashCode =>
      Object.hash(cv, declaration, Object.hashAll(specifiers), source);

  @override
  String toString() => 'ExportNamedDeclaration()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'ExportNamedDeclaration',
        if (cv != null) 'cv': cv,
        if (declaration != null) 'declaration': declaration!.toJson(),
        'specifiers': [for (final s in specifiers) s.toJson()],
        if (source != null) 'source': source!.toJson()..remove('type'),
      };

  factory ExportNamedDeclaration.fromJson(Map<String, Object?> json,
      [int depth = 0]) {
    final s = json['specifiers'];
    if (s is! List) {
      throw AstFormatException(
          'expected array specifiers in ExportNamedDeclaration, got \${describeJson(s)}');
    }
    return ExportNamedDeclaration(
      cv: optCv(json),
      declaration:
          json.containsKey('declaration') && json['declaration'] != null
              ? Declaration.fromJson(json['declaration'], depth)
              : null,
      specifiers: [
        for (final e in s)
          ExportSpecifier.fromJson(asObject(e, 'ExportSpecifier'), depth)
      ],
      source: json.containsKey('source') && json['source'] != null
          ? StringLiteral.fromJson(
              asObject(json['source'], 'ExportNamedDeclaration.source'), depth)
          : null,
    );
  }
}

/// One `{ … }` entry of an [ExportNamedDeclaration]. Carries its own
/// `"type": "ExportSpecifier"` tag.
final class ExportSpecifier {
  const ExportSpecifier({required this.local, required this.exported});

  /// The name bound inside this module.
  final Identifier local;

  /// The name exposed to importers.
  final Identifier exported;

  bool eqIgnoringCv(ExportSpecifier other) =>
      local.eqIgnoringCv(other.local) && exported.eqIgnoringCv(other.exported);

  @override
  bool operator ==(Object other) =>
      other is ExportSpecifier &&
      other.local == local &&
      other.exported == exported;

  @override
  int get hashCode => Object.hash(local, exported);

  @override
  String toString() => 'ExportSpecifier()';

  Map<String, Object?> toJson() => {
        'type': 'ExportSpecifier',
        'local': local.toJson()..remove('type'),
        'exported': exported.toJson()..remove('type'),
      };

  factory ExportSpecifier.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      ExportSpecifier(
        local: Identifier.fromJson(
            asObject(reqField(json, 'local'), 'ExportSpecifier.local'), depth),
        exported: Identifier.fromJson(
            asObject(reqField(json, 'exported'), 'ExportSpecifier.exported'),
            depth),
      );
}

/// `export default <expr | function | class>`.
final class ExportDefaultDeclaration extends Declaration {
  const ExportDefaultDeclaration({this.cv, required this.declaration});

  final CvId? cv;
  final ExportDefaultKind declaration;

  @override
  bool eqIgnoringCv(Declaration other) =>
      other is ExportDefaultDeclaration &&
      declaration.eqIgnoringCv(other.declaration);

  @override
  bool operator ==(Object other) =>
      other is ExportDefaultDeclaration &&
      other.cv == cv &&
      other.declaration == declaration;

  @override
  int get hashCode => Object.hash(cv, declaration);

  @override
  String toString() => 'ExportDefaultDeclaration()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'ExportDefaultDeclaration',
        if (cv != null) 'cv': cv,
        'declaration': declaration.toJson(),
      };

  factory ExportDefaultDeclaration.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      ExportDefaultDeclaration(
        cv: optCv(json),
        declaration:
            ExportDefaultKind.fromJson(reqField(json, 'declaration'), depth),
      );
}

/// The operand of an [ExportDefaultDeclaration]. Untagged: the wire
/// is the inner node's own `{"type": …}` object.
sealed class ExportDefaultKind {
  const ExportDefaultKind();

  bool eqIgnoringCv(ExportDefaultKind other);

  Map<String, Object?> toJson();

  factory ExportDefaultKind.fromJson(Object? json, [int depth = 0]) {
    final map = asObject(json, 'ExportDefaultKind');
    final type = reqString(map, 'type', 'ExportDefaultKind');
    // Serde tries Expression first, but the tag sets are disjoint
    // (no Expression tag is FunctionDeclaration/ClassDeclaration),
    // so switching on the declaration tags first agrees on every
    // input.
    switch (type) {
      case 'FunctionDeclaration':
        return DefaultFunction(FunctionDeclaration.fromJson(map, depth));
      case 'ClassDeclaration':
        return DefaultClass(ClassDeclaration.fromJson(map, depth));
      default:
        return DefaultExpression(Expression.fromJson(map, depth));
    }
  }
}

/// `export default <expr>;`.
final class DefaultExpression extends ExportDefaultKind {
  const DefaultExpression(this.expression);

  final Expression expression;

  @override
  bool eqIgnoringCv(ExportDefaultKind other) =>
      other is DefaultExpression && expression.eqIgnoringCv(other.expression);

  @override
  bool operator ==(Object other) =>
      other is DefaultExpression && other.expression == expression;

  @override
  int get hashCode => expression.hashCode;

  @override
  String toString() => 'DefaultExpression($expression)';

  @override
  Map<String, Object?> toJson() => expression.toJson();
}

/// `export default function f(){}`.
final class DefaultFunction extends ExportDefaultKind {
  const DefaultFunction(this.function);

  final FunctionDeclaration function;

  @override
  bool eqIgnoringCv(ExportDefaultKind other) =>
      other is DefaultFunction && function.eqIgnoringCv(other.function);

  @override
  bool operator ==(Object other) =>
      other is DefaultFunction && other.function == function;

  @override
  int get hashCode => function.hashCode;

  @override
  String toString() => 'DefaultFunction($function)';

  @override
  Map<String, Object?> toJson() => function.toJson();
}

/// `export default class C {}`.
final class DefaultClass extends ExportDefaultKind {
  const DefaultClass(this.clazz);

  final ClassDeclaration clazz;

  @override
  bool eqIgnoringCv(ExportDefaultKind other) =>
      other is DefaultClass && clazz.eqIgnoringCv(other.clazz);

  @override
  bool operator ==(Object other) =>
      other is DefaultClass && other.clazz == clazz;

  @override
  int get hashCode => clazz.hashCode;

  @override
  String toString() => 'DefaultClass($clazz)';

  @override
  Map<String, Object?> toJson() => clazz.toJson();
}

/// `export * from "y"`. `exported` is the `as ns` name (None for bare
/// `export *`).
final class ExportAllDeclaration extends Declaration {
  const ExportAllDeclaration({this.cv, this.exported, required this.source});

  final CvId? cv;
  final Identifier? exported;
  final StringLiteral source;

  @override
  bool eqIgnoringCv(Declaration other) =>
      other is ExportAllDeclaration &&
      eqOpt(exported, other.exported, (a, b) => a.eqIgnoringCv(b)) &&
      source.eqIgnoringCv(other.source);

  @override
  bool operator ==(Object other) =>
      other is ExportAllDeclaration &&
      other.cv == cv &&
      other.exported == exported &&
      other.source == source;

  @override
  int get hashCode => Object.hash(cv, exported, source);

  @override
  String toString() => 'ExportAllDeclaration()';

  @override
  Map<String, Object?> toJson() => {
        'type': 'ExportAllDeclaration',
        if (cv != null) 'cv': cv,
        if (exported != null) 'exported': exported!.toJson()..remove('type'),
        'source': source.toJson()..remove('type'),
      };

  factory ExportAllDeclaration.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      ExportAllDeclaration(
        cv: optCv(json),
        exported: json.containsKey('exported') && json['exported'] != null
            ? Identifier.fromJson(
                asObject(json['exported'], 'ExportAllDeclaration.exported'),
                depth)
            : null,
        source: StringLiteral.fromJson(
            asObject(reqField(json, 'source'), 'ExportAllDeclaration.source'),
            depth),
      );
}

bool _listsEqual<T>(List<T> a, List<T> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}
