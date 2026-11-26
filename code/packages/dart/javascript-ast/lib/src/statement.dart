/// ESTree-compatible statement nodes: the [Statement] untagged
/// union, the [TaggedStatement] tagged union, every payload struct,
/// and the `Statement.*` convenience constructors.
///
/// Ownership: as in `expression.dart` — fields are final but
/// component lists stay growable; never mutate them after
/// construction (see the module docs there for why).
library;

import 'declaration.dart' show Declaration, VariableDeclaration;
import 'equality.dart';
import 'expression.dart';
import 'program.dart' show CvId;

/// Tagged union of every statement variant.
///
/// The `Declaration` arm is untagged: `{"type":
/// "VariableDeclaration", ...}` deserializes into a declaration, so
/// consumers expecting ESTree's flatter shape keep working.
sealed class Statement {
  const Statement();

  bool eqIgnoringCv(Statement other);

  Map<String, Object?> toJson();

  factory Statement.fromJson(Object? json, [int depth = 0]) {
    depth = nestDepth(depth);
    final map = asObject(json, 'Statement');
    final type = reqString(map, 'type', 'Statement');
    // Declaration tags deserialize into the Declaration arm;
    // everything else goes through TaggedStatement. Serde tries the
    // Tagged arm first, but the tag sets are disjoint so switching
    // on the declaration tags first agrees on every input.
    switch (type) {
      case 'VariableDeclaration':
      case 'FunctionDeclaration':
      case 'ClassDeclaration':
      case 'ImportDeclaration':
      case 'ExportNamedDeclaration':
      case 'ExportDefaultDeclaration':
      case 'ExportAllDeclaration':
        return DeclarationStatement(Declaration.fromJson(map, depth));
      default:
        return Tagged(TaggedStatement.fromJson(map, depth));
    }
  }

  static Statement expressionStatement(ExpressionStatement s) =>
      Tagged(TaggedStatementExpression(s));
  static Statement blockStatement(BlockStatement s) =>
      Tagged(TaggedStatementBlock(s));
  static Statement ifStatement(IfStatement s) => Tagged(TaggedStatementIf(s));
  static Statement whileStatement(WhileStatement s) =>
      Tagged(TaggedStatementWhile(s));
  static Statement doWhileStatement(DoWhileStatement s) =>
      Tagged(TaggedStatementDoWhile(s));
  static Statement forStatement(ForStatement s) =>
      Tagged(TaggedStatementFor(s));
  static Statement forInStatement(ForInStatement s) =>
      Tagged(TaggedStatementForIn(s));
  static Statement forOfStatement(ForOfStatement s) =>
      Tagged(TaggedStatementForOf(s));
  static Statement returnStatement(ReturnStatement s) =>
      Tagged(TaggedStatementReturn(s));
  static Statement breakStatement(BreakStatement s) =>
      Tagged(TaggedStatementBreak(s));
  static Statement continueStatement(ContinueStatement s) =>
      Tagged(TaggedStatementContinue(s));
  static Statement labeledStatement(LabeledStatement s) =>
      Tagged(TaggedStatementLabeled(s));
  static Statement throwStatement(ThrowStatement s) =>
      Tagged(TaggedStatementThrow(s));
  static Statement switchStatement(SwitchStatement s) =>
      Tagged(TaggedStatementSwitch(s));
  static Statement tryStatement(TryStatement s) =>
      Tagged(TaggedStatementTry(s));
  static Statement emptyStatement(EmptyStatement s) =>
      Tagged(TaggedStatementEmpty(s));
  static Statement debuggerStatement(DebuggerStatement s) =>
      Tagged(TaggedStatementDebugger(s));
  static Statement withStatement(WithStatement s) =>
      Tagged(TaggedStatementWith(s));
}

/// A non-declaration statement.
final class Tagged extends Statement {
  const Tagged(this.statement);

  final TaggedStatement statement;

  @override
  bool eqIgnoringCv(Statement other) =>
      other is Tagged && statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is Tagged && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'Tagged($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

/// A declaration in statement position.
final class DeclarationStatement extends Statement {
  const DeclarationStatement(this.declaration);

  final Declaration declaration;

  @override
  bool eqIgnoringCv(Statement other) =>
      other is DeclarationStatement &&
      declaration.eqIgnoringCv(other.declaration);

  @override
  bool operator ==(Object other) =>
      other is DeclarationStatement && other.declaration == declaration;

  @override
  int get hashCode => declaration.hashCode;

  @override
  String toString() => 'DeclarationStatement($declaration)';

  @override
  Map<String, Object?> toJson() => declaration.toJson();
}

/// The non-declaration statement variants, tagged on the wire.
sealed class TaggedStatement {
  const TaggedStatement();

  bool eqIgnoringCv(TaggedStatement other);

  Map<String, Object?> toJson();

  factory TaggedStatement.fromJson(Map<String, Object?> json, [int depth = 0]) {
    final type = reqString(json, 'type', 'TaggedStatement');
    switch (type) {
      case 'ExpressionStatement':
        return TaggedStatementExpression(
            ExpressionStatement.fromJson(json, depth));
      case 'BlockStatement':
        return TaggedStatementBlock(BlockStatement.fromJson(json, depth));
      case 'IfStatement':
        return TaggedStatementIf(IfStatement.fromJson(json, depth));
      case 'WhileStatement':
        return TaggedStatementWhile(WhileStatement.fromJson(json, depth));
      case 'DoWhileStatement':
        return TaggedStatementDoWhile(DoWhileStatement.fromJson(json, depth));
      case 'ForStatement':
        return TaggedStatementFor(ForStatement.fromJson(json, depth));
      case 'ForInStatement':
        return TaggedStatementForIn(ForInStatement.fromJson(json, depth));
      case 'ForOfStatement':
        return TaggedStatementForOf(ForOfStatement.fromJson(json, depth));
      case 'ReturnStatement':
        return TaggedStatementReturn(ReturnStatement.fromJson(json, depth));
      case 'BreakStatement':
        return TaggedStatementBreak(BreakStatement.fromJson(json, depth));
      case 'ContinueStatement':
        return TaggedStatementContinue(ContinueStatement.fromJson(json, depth));
      case 'LabeledStatement':
        return TaggedStatementLabeled(LabeledStatement.fromJson(json, depth));
      case 'ThrowStatement':
        return TaggedStatementThrow(ThrowStatement.fromJson(json, depth));
      case 'SwitchStatement':
        return TaggedStatementSwitch(SwitchStatement.fromJson(json, depth));
      case 'TryStatement':
        return TaggedStatementTry(TryStatement.fromJson(json, depth));
      case 'EmptyStatement':
        return TaggedStatementEmpty(EmptyStatement.fromJson(json, depth));
      case 'DebuggerStatement':
        return TaggedStatementDebugger(DebuggerStatement.fromJson(json, depth));
      case 'WithStatement':
        return TaggedStatementWith(WithStatement.fromJson(json, depth));
      default:
        throw AstFormatException(
            'unknown TaggedStatement type: ${describeJson(type)}');
    }
  }
}

final class TaggedStatementExpression extends TaggedStatement {
  const TaggedStatementExpression(this.statement);

  final ExpressionStatement statement;

  @override
  bool eqIgnoringCv(TaggedStatement other) =>
      other is TaggedStatementExpression &&
      statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is TaggedStatementExpression && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'TaggedStatementExpression($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

final class TaggedStatementBlock extends TaggedStatement {
  const TaggedStatementBlock(this.statement);

  final BlockStatement statement;

  @override
  bool eqIgnoringCv(TaggedStatement other) =>
      other is TaggedStatementBlock && statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is TaggedStatementBlock && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'TaggedStatementBlock($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

final class TaggedStatementIf extends TaggedStatement {
  const TaggedStatementIf(this.statement);

  final IfStatement statement;

  @override
  bool eqIgnoringCv(TaggedStatement other) =>
      other is TaggedStatementIf && statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is TaggedStatementIf && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'TaggedStatementIf($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

final class TaggedStatementWhile extends TaggedStatement {
  const TaggedStatementWhile(this.statement);

  final WhileStatement statement;

  @override
  bool eqIgnoringCv(TaggedStatement other) =>
      other is TaggedStatementWhile && statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is TaggedStatementWhile && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'TaggedStatementWhile($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

final class TaggedStatementDoWhile extends TaggedStatement {
  const TaggedStatementDoWhile(this.statement);

  final DoWhileStatement statement;

  @override
  bool eqIgnoringCv(TaggedStatement other) =>
      other is TaggedStatementDoWhile &&
      statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is TaggedStatementDoWhile && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'TaggedStatementDoWhile($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

final class TaggedStatementFor extends TaggedStatement {
  const TaggedStatementFor(this.statement);

  final ForStatement statement;

  @override
  bool eqIgnoringCv(TaggedStatement other) =>
      other is TaggedStatementFor && statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is TaggedStatementFor && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'TaggedStatementFor($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

final class TaggedStatementForIn extends TaggedStatement {
  const TaggedStatementForIn(this.statement);

  final ForInStatement statement;

  @override
  bool eqIgnoringCv(TaggedStatement other) =>
      other is TaggedStatementForIn && statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is TaggedStatementForIn && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'TaggedStatementForIn($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

final class TaggedStatementForOf extends TaggedStatement {
  const TaggedStatementForOf(this.statement);

  final ForOfStatement statement;

  @override
  bool eqIgnoringCv(TaggedStatement other) =>
      other is TaggedStatementForOf && statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is TaggedStatementForOf && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'TaggedStatementForOf($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

final class TaggedStatementReturn extends TaggedStatement {
  const TaggedStatementReturn(this.statement);

  final ReturnStatement statement;

  @override
  bool eqIgnoringCv(TaggedStatement other) =>
      other is TaggedStatementReturn && statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is TaggedStatementReturn && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'TaggedStatementReturn($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

final class TaggedStatementBreak extends TaggedStatement {
  const TaggedStatementBreak(this.statement);

  final BreakStatement statement;

  @override
  bool eqIgnoringCv(TaggedStatement other) =>
      other is TaggedStatementBreak && statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is TaggedStatementBreak && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'TaggedStatementBreak($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

final class TaggedStatementContinue extends TaggedStatement {
  const TaggedStatementContinue(this.statement);

  final ContinueStatement statement;

  @override
  bool eqIgnoringCv(TaggedStatement other) =>
      other is TaggedStatementContinue &&
      statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is TaggedStatementContinue && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'TaggedStatementContinue($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

final class TaggedStatementLabeled extends TaggedStatement {
  const TaggedStatementLabeled(this.statement);

  final LabeledStatement statement;

  @override
  bool eqIgnoringCv(TaggedStatement other) =>
      other is TaggedStatementLabeled &&
      statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is TaggedStatementLabeled && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'TaggedStatementLabeled($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

final class TaggedStatementThrow extends TaggedStatement {
  const TaggedStatementThrow(this.statement);

  final ThrowStatement statement;

  @override
  bool eqIgnoringCv(TaggedStatement other) =>
      other is TaggedStatementThrow && statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is TaggedStatementThrow && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'TaggedStatementThrow($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

final class TaggedStatementSwitch extends TaggedStatement {
  const TaggedStatementSwitch(this.statement);

  final SwitchStatement statement;

  @override
  bool eqIgnoringCv(TaggedStatement other) =>
      other is TaggedStatementSwitch && statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is TaggedStatementSwitch && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'TaggedStatementSwitch($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

final class TaggedStatementTry extends TaggedStatement {
  const TaggedStatementTry(this.statement);

  final TryStatement statement;

  @override
  bool eqIgnoringCv(TaggedStatement other) =>
      other is TaggedStatementTry && statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is TaggedStatementTry && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'TaggedStatementTry($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

final class TaggedStatementEmpty extends TaggedStatement {
  const TaggedStatementEmpty(this.statement);

  final EmptyStatement statement;

  @override
  bool eqIgnoringCv(TaggedStatement other) =>
      other is TaggedStatementEmpty && statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is TaggedStatementEmpty && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'TaggedStatementEmpty($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

final class TaggedStatementDebugger extends TaggedStatement {
  const TaggedStatementDebugger(this.statement);

  final DebuggerStatement statement;

  @override
  bool eqIgnoringCv(TaggedStatement other) =>
      other is TaggedStatementDebugger &&
      statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is TaggedStatementDebugger && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'TaggedStatementDebugger($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

final class TaggedStatementWith extends TaggedStatement {
  const TaggedStatementWith(this.statement);

  final WithStatement statement;

  @override
  bool eqIgnoringCv(TaggedStatement other) =>
      other is TaggedStatementWith && statement.eqIgnoringCv(other.statement);

  @override
  bool operator ==(Object other) =>
      other is TaggedStatementWith && other.statement == statement;

  @override
  int get hashCode => statement.hashCode;

  @override
  String toString() => 'TaggedStatementWith($statement)';

  @override
  Map<String, Object?> toJson() => statement.toJson();
}

/// `expr;` — an expression evaluated for side effects.
final class ExpressionStatement {
  const ExpressionStatement({this.cv, required this.expression});

  final CvId? cv;
  final Expression expression;

  bool eqIgnoringCv(ExpressionStatement other) =>
      expression.eqIgnoringCv(other.expression);

  @override
  bool operator ==(Object other) =>
      other is ExpressionStatement &&
      other.cv == cv &&
      other.expression == expression;

  @override
  int get hashCode => Object.hash(cv, expression);

  @override
  String toString() => 'ExpressionStatement()';

  Map<String, Object?> toJson() => {
        'type': 'ExpressionStatement',
        if (cv != null) 'cv': cv,
        'expression': expression.toJson(),
      };

  factory ExpressionStatement.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      ExpressionStatement(
        cv: optCv(json),
        expression: reqExpr(json, 'expression', 'ExpressionStatement', depth),
      );
}

/// `{ stmt; … }`. Introduces a block scope for `let` / `const`.
final class BlockStatement {
  const BlockStatement({this.cv, this.body = const []});

  final CvId? cv;
  final List<Statement> body;

  bool eqIgnoringCv(BlockStatement other) =>
      eqList(body, other.body, (a, b) => a.eqIgnoringCv(b));

  @override
  bool operator ==(Object other) =>
      other is BlockStatement &&
      other.cv == cv &&
      _listsEqual(other.body, body);

  @override
  int get hashCode => Object.hash(cv, Object.hashAll(body));

  @override
  String toString() => 'BlockStatement()';

  Map<String, Object?> toJson() => {
        'type': 'BlockStatement',
        if (cv != null) 'cv': cv,
        'body': [for (final s in body) s.toJson()],
      };

  factory BlockStatement.fromJson(Map<String, Object?> json, [int depth = 0]) {
    final b = json['body'];
    if (b is! List) {
      throw AstFormatException(
          'expected array body in BlockStatement, got \${describeJson(b)}');
    }
    return BlockStatement(
      cv: optCv(json),
      body: [for (final e in b) Statement.fromJson(e, depth)],
    );
  }
}

/// `if (test) consequent` or `… else alternate`.
final class IfStatement {
  const IfStatement(
      {this.cv, required this.test, required this.consequent, this.alternate});

  final CvId? cv;
  final Expression test;
  final Statement consequent;
  final Statement? alternate;

  bool eqIgnoringCv(IfStatement other) =>
      test.eqIgnoringCv(other.test) &&
      consequent.eqIgnoringCv(other.consequent) &&
      eqOpt(alternate, other.alternate, (a, b) => a.eqIgnoringCv(b));

  @override
  bool operator ==(Object other) =>
      other is IfStatement &&
      other.cv == cv &&
      other.test == test &&
      other.consequent == consequent &&
      other.alternate == alternate;

  @override
  int get hashCode => Object.hash(cv, test, consequent, alternate);

  @override
  String toString() => 'IfStatement()';

  Map<String, Object?> toJson() => {
        'type': 'IfStatement',
        if (cv != null) 'cv': cv,
        'test': test.toJson(),
        'consequent': consequent.toJson(),
        if (alternate != null) 'alternate': alternate!.toJson(),
      };

  factory IfStatement.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      IfStatement(
        cv: optCv(json),
        test: reqExpr(json, 'test', 'IfStatement', depth),
        consequent: Statement.fromJson(reqField(json, 'consequent'), depth),
        alternate: json.containsKey('alternate') && json['alternate'] != null
            ? Statement.fromJson(json['alternate'], depth)
            : null,
      );
}

/// `while (test) body`.
final class WhileStatement {
  const WhileStatement({this.cv, required this.test, required this.body});

  final CvId? cv;
  final Expression test;
  final Statement body;

  bool eqIgnoringCv(WhileStatement other) =>
      test.eqIgnoringCv(other.test) && body.eqIgnoringCv(other.body);

  @override
  bool operator ==(Object other) =>
      other is WhileStatement &&
      other.cv == cv &&
      other.test == test &&
      other.body == body;

  @override
  int get hashCode => Object.hash(cv, test, body);

  @override
  String toString() => 'WhileStatement()';

  Map<String, Object?> toJson() => {
        'type': 'WhileStatement',
        if (cv != null) 'cv': cv,
        'test': test.toJson(),
        'body': body.toJson(),
      };

  factory WhileStatement.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      WhileStatement(
        cv: optCv(json),
        test: reqExpr(json, 'test', 'WhileStatement', depth),
        body: Statement.fromJson(reqField(json, 'body'), depth),
      );
}

/// `with (object) body` — the legacy scope-injection statement.
/// Structurally mirrors [WhileStatement].
final class WithStatement {
  const WithStatement({this.cv, required this.object, required this.body});

  final CvId? cv;
  final Expression object;
  final Statement body;

  bool eqIgnoringCv(WithStatement other) =>
      object.eqIgnoringCv(other.object) && body.eqIgnoringCv(other.body);

  @override
  bool operator ==(Object other) =>
      other is WithStatement &&
      other.cv == cv &&
      other.object == object &&
      other.body == body;

  @override
  int get hashCode => Object.hash(cv, object, body);

  @override
  String toString() => 'WithStatement()';

  Map<String, Object?> toJson() => {
        'type': 'WithStatement',
        if (cv != null) 'cv': cv,
        'object': object.toJson(),
        'body': body.toJson(),
      };

  factory WithStatement.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      WithStatement(
        cv: optCv(json),
        object: reqExpr(json, 'object', 'WithStatement', depth),
        body: Statement.fromJson(reqField(json, 'body'), depth),
      );
}

/// `do body while (test)`. Field order follows execution order
/// (`body` before `test`), matching ESTree.
final class DoWhileStatement {
  const DoWhileStatement({this.cv, required this.body, required this.test});

  final CvId? cv;
  final Statement body;
  final Expression test;

  bool eqIgnoringCv(DoWhileStatement other) =>
      body.eqIgnoringCv(other.body) && test.eqIgnoringCv(other.test);

  @override
  bool operator ==(Object other) =>
      other is DoWhileStatement &&
      other.cv == cv &&
      other.body == body &&
      other.test == test;

  @override
  int get hashCode => Object.hash(cv, body, test);

  @override
  String toString() => 'DoWhileStatement()';

  Map<String, Object?> toJson() => {
        'type': 'DoWhileStatement',
        if (cv != null) 'cv': cv,
        'body': body.toJson(),
        'test': test.toJson(),
      };

  factory DoWhileStatement.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      DoWhileStatement(
        cv: optCv(json),
        body: Statement.fromJson(reqField(json, 'body'), depth),
        test: reqExpr(json, 'test', 'DoWhileStatement', depth),
      );
}

/// `for (init; test; update) body`. All three head clauses optional.
final class ForStatement {
  const ForStatement(
      {this.cv, this.init, this.test, this.update, required this.body});

  final CvId? cv;
  final ForInit? init;
  final Expression? test;
  final Expression? update;
  final Statement body;

  bool eqIgnoringCv(ForStatement other) =>
      eqOpt(init, other.init, (a, b) => a.eqIgnoringCv(b)) &&
      eqOptExpression(test, other.test) &&
      eqOptExpression(update, other.update) &&
      body.eqIgnoringCv(other.body);

  @override
  bool operator ==(Object other) =>
      other is ForStatement &&
      other.cv == cv &&
      other.init == init &&
      other.test == test &&
      other.update == update &&
      other.body == body;

  @override
  int get hashCode => Object.hash(cv, init, test, update, body);

  @override
  String toString() => 'ForStatement()';

  Map<String, Object?> toJson() => {
        'type': 'ForStatement',
        if (cv != null) 'cv': cv,
        if (init != null) 'init': init!.toJson(),
        if (test != null) 'test': test!.toJson(),
        if (update != null) 'update': update!.toJson(),
        'body': body.toJson(),
      };

  factory ForStatement.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      ForStatement(
        cv: optCv(json),
        init: json.containsKey('init') && json['init'] != null
            ? ForInit.fromJson(json['init'], depth)
            : null,
        test: optExpr(json, 'test', depth),
        update: optExpr(json, 'update', depth),
        body: Statement.fromJson(reqField(json, 'body'), depth),
      );
}

/// The `init` clause of a [ForStatement]: a fresh declaration or an
/// expression. Untagged: a declaration carries `kind`, an expression
/// carries `type` — tried in that order.
sealed class ForInit {
  const ForInit();

  bool eqIgnoringCv(ForInit other);

  Map<String, Object?> toJson();

  factory ForInit.fromJson(Object? json, [int depth = 0]) {
    final map = asObject(json, 'ForInit');
    // Order mirrors serde's untagged try-order: VariableDeclaration
    // (identified by `kind`) first.
    if (map.containsKey('kind')) {
      return ForInitDeclaration(VariableDeclaration.fromJson(map, depth));
    }
    return ForInitExpression(Expression.fromJson(map, depth));
  }
}

/// A declaration `for` init.
final class ForInitDeclaration extends ForInit {
  const ForInitDeclaration(this.declaration);

  final VariableDeclaration declaration;

  @override
  bool eqIgnoringCv(ForInit other) =>
      other is ForInitDeclaration &&
      declaration.eqIgnoringCv(other.declaration);

  @override
  bool operator ==(Object other) =>
      other is ForInitDeclaration && other.declaration == declaration;

  @override
  int get hashCode => declaration.hashCode;

  @override
  String toString() => 'ForInitDeclaration($declaration)';

  @override
  Map<String, Object?> toJson() {
    final json = declaration.toJson();
    json.remove('type');
    return json;
  }
}

/// An expression `for` init.
final class ForInitExpression extends ForInit {
  const ForInitExpression(this.expression);

  final Expression expression;

  @override
  bool eqIgnoringCv(ForInit other) =>
      other is ForInitExpression && expression.eqIgnoringCv(other.expression);

  @override
  bool operator ==(Object other) =>
      other is ForInitExpression && other.expression == expression;

  @override
  int get hashCode => expression.hashCode;

  @override
  String toString() => 'ForInitExpression($expression)';

  @override
  Map<String, Object?> toJson() => expression.toJson();
}

/// `for (left in right) body`.
final class ForInStatement {
  const ForInStatement(
      {this.cv, required this.left, required this.right, required this.body});

  final CvId? cv;
  final ForInit left;
  final Expression right;
  final Statement body;

  bool eqIgnoringCv(ForInStatement other) =>
      left.eqIgnoringCv(other.left) &&
      right.eqIgnoringCv(other.right) &&
      body.eqIgnoringCv(other.body);

  @override
  bool operator ==(Object other) =>
      other is ForInStatement &&
      other.cv == cv &&
      other.left == left &&
      other.right == right &&
      other.body == body;

  @override
  int get hashCode => Object.hash(cv, left, right, body);

  @override
  String toString() => 'ForInStatement()';

  Map<String, Object?> toJson() => {
        'type': 'ForInStatement',
        if (cv != null) 'cv': cv,
        'left': left.toJson(),
        'right': right.toJson(),
        'body': body.toJson(),
      };

  factory ForInStatement.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      ForInStatement(
        cv: optCv(json),
        left: ForInit.fromJson(reqField(json, 'left'), depth),
        right: reqExpr(json, 'right', 'ForInStatement', depth),
        body: Statement.fromJson(reqField(json, 'body'), depth),
      );
}

/// `for (left of right) body`.
final class ForOfStatement {
  const ForOfStatement(
      {this.cv, required this.left, required this.right, required this.body});

  final CvId? cv;
  final ForInit left;
  final Expression right;
  final Statement body;

  bool eqIgnoringCv(ForOfStatement other) =>
      left.eqIgnoringCv(other.left) &&
      right.eqIgnoringCv(other.right) &&
      body.eqIgnoringCv(other.body);

  @override
  bool operator ==(Object other) =>
      other is ForOfStatement &&
      other.cv == cv &&
      other.left == left &&
      other.right == right &&
      other.body == body;

  @override
  int get hashCode => Object.hash(cv, left, right, body);

  @override
  String toString() => 'ForOfStatement()';

  Map<String, Object?> toJson() => {
        'type': 'ForOfStatement',
        if (cv != null) 'cv': cv,
        'left': left.toJson(),
        'right': right.toJson(),
        'body': body.toJson(),
      };

  factory ForOfStatement.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      ForOfStatement(
        cv: optCv(json),
        left: ForInit.fromJson(reqField(json, 'left'), depth),
        right: reqExpr(json, 'right', 'ForOfStatement', depth),
        body: Statement.fromJson(reqField(json, 'body'), depth),
      );
}

/// `return;` or `return expr;`.
final class ReturnStatement {
  const ReturnStatement({this.cv, this.argument});

  final CvId? cv;
  final Expression? argument;

  bool eqIgnoringCv(ReturnStatement other) =>
      eqOptExpression(argument, other.argument);

  @override
  bool operator ==(Object other) =>
      other is ReturnStatement && other.cv == cv && other.argument == argument;

  @override
  int get hashCode => Object.hash(cv, argument);

  @override
  String toString() => 'ReturnStatement()';

  Map<String, Object?> toJson() => {
        'type': 'ReturnStatement',
        if (cv != null) 'cv': cv,
        if (argument != null) 'argument': argument!.toJson(),
      };

  factory ReturnStatement.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      ReturnStatement(
        cv: optCv(json),
        argument: optExpr(json, 'argument', depth),
      );
}

/// `break;` or `break label;`.
final class BreakStatement {
  const BreakStatement({this.cv, this.label});

  final CvId? cv;
  final Identifier? label;

  bool eqIgnoringCv(BreakStatement other) =>
      eqOpt(label, other.label, (a, b) => a.eqIgnoringCv(b));

  @override
  bool operator ==(Object other) =>
      other is BreakStatement && other.cv == cv && other.label == label;

  @override
  int get hashCode => Object.hash(cv, label);

  @override
  String toString() => 'BreakStatement()';

  Map<String, Object?> toJson() => {
        'type': 'BreakStatement',
        if (cv != null) 'cv': cv,
        if (label != null) 'label': label!.toJson()..remove('type'),
      };

  factory BreakStatement.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      BreakStatement(
        cv: optCv(json),
        label: json.containsKey('label') && json['label'] != null
            ? Identifier.fromJson(
                asObject(json['label'], 'BreakStatement.label'), depth)
            : null,
      );
}

/// `continue;` or `continue label;`.
final class ContinueStatement {
  const ContinueStatement({this.cv, this.label});

  final CvId? cv;
  final Identifier? label;

  bool eqIgnoringCv(ContinueStatement other) =>
      eqOpt(label, other.label, (a, b) => a.eqIgnoringCv(b));

  @override
  bool operator ==(Object other) =>
      other is ContinueStatement && other.cv == cv && other.label == label;

  @override
  int get hashCode => Object.hash(cv, label);

  @override
  String toString() => 'ContinueStatement()';

  Map<String, Object?> toJson() => {
        'type': 'ContinueStatement',
        if (cv != null) 'cv': cv,
        if (label != null) 'label': label!.toJson()..remove('type'),
      };

  factory ContinueStatement.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      ContinueStatement(
        cv: optCv(json),
        label: json.containsKey('label') && json['label'] != null
            ? Identifier.fromJson(
                asObject(json['label'], 'ContinueStatement.label'), depth)
            : null,
      );
}

/// `label: stmt`.
final class LabeledStatement {
  const LabeledStatement({this.cv, required this.label, required this.body});

  final CvId? cv;
  final Identifier label;
  final Statement body;

  bool eqIgnoringCv(LabeledStatement other) =>
      label.eqIgnoringCv(other.label) && body.eqIgnoringCv(other.body);

  @override
  bool operator ==(Object other) =>
      other is LabeledStatement &&
      other.cv == cv &&
      other.label == label &&
      other.body == body;

  @override
  int get hashCode => Object.hash(cv, label, body);

  @override
  String toString() => 'LabeledStatement()';

  Map<String, Object?> toJson() => {
        'type': 'LabeledStatement',
        if (cv != null) 'cv': cv,
        'label': label.toJson()..remove('type'),
        'body': body.toJson(),
      };

  factory LabeledStatement.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      LabeledStatement(
        cv: optCv(json),
        label: Identifier.fromJson(
            asObject(reqField(json, 'label'), 'LabeledStatement.label'), depth),
        body: Statement.fromJson(reqField(json, 'body'), depth),
      );
}

/// `throw expr;`. The argument is non-optional (`throw;` is a
/// SyntaxError).
final class ThrowStatement {
  const ThrowStatement({this.cv, required this.argument});

  final CvId? cv;
  final Expression argument;

  bool eqIgnoringCv(ThrowStatement other) =>
      argument.eqIgnoringCv(other.argument);

  @override
  bool operator ==(Object other) =>
      other is ThrowStatement && other.cv == cv && other.argument == argument;

  @override
  int get hashCode => Object.hash(cv, argument);

  @override
  String toString() => 'ThrowStatement()';

  Map<String, Object?> toJson() => {
        'type': 'ThrowStatement',
        if (cv != null) 'cv': cv,
        'argument': argument.toJson(),
      };

  factory ThrowStatement.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      ThrowStatement(
        cv: optCv(json),
        argument: reqExpr(json, 'argument', 'ThrowStatement', depth),
      );
}

/// `switch (discriminant) { … }`. ESTree shape with `discriminant`
/// and `cases`.
final class SwitchStatement {
  const SwitchStatement(
      {this.cv, required this.discriminant, this.cases = const []});

  final CvId? cv;
  final Expression discriminant;
  final List<SwitchCase> cases;

  bool eqIgnoringCv(SwitchStatement other) =>
      discriminant.eqIgnoringCv(other.discriminant) &&
      eqList(cases, other.cases, (a, b) => a.eqIgnoringCv(b));

  @override
  bool operator ==(Object other) =>
      other is SwitchStatement &&
      other.cv == cv &&
      other.discriminant == discriminant &&
      _listsEqual(other.cases, cases);

  @override
  int get hashCode => Object.hash(cv, discriminant, Object.hashAll(cases));

  @override
  String toString() => 'SwitchStatement()';

  Map<String, Object?> toJson() => {
        'type': 'SwitchStatement',
        if (cv != null) 'cv': cv,
        'discriminant': discriminant.toJson(),
        'cases': [for (final c in cases) c.toJson()],
      };

  factory SwitchStatement.fromJson(Map<String, Object?> json, [int depth = 0]) {
    final c = json['cases'];
    if (c is! List) {
      throw AstFormatException(
          'expected array cases in SwitchStatement, got \${describeJson(c)}');
    }
    return SwitchStatement(
      cv: optCv(json),
      discriminant: reqExpr(json, 'discriminant', 'SwitchStatement', depth),
      cases: [
        for (final e in c) SwitchCase.fromJson(asObject(e, 'SwitchCase'), depth)
      ],
    );
  }
}

/// One arm of a [SwitchStatement]. `test` is null for `default:` —
/// and unlike every other optional field it serializes
/// present-as-null (`"test": null`), matching ESTree.
final class SwitchCase {
  const SwitchCase({this.cv, this.test, this.consequent = const []});

  final CvId? cv;
  final Expression? test;
  final List<Statement> consequent;

  bool eqIgnoringCv(SwitchCase other) =>
      eqOptExpression(test, other.test) &&
      eqList(consequent, other.consequent, (a, b) => a.eqIgnoringCv(b));

  @override
  bool operator ==(Object other) =>
      other is SwitchCase &&
      other.cv == cv &&
      other.test == test &&
      _listsEqual(other.consequent, consequent);

  @override
  int get hashCode => Object.hash(cv, test, Object.hashAll(consequent));

  @override
  String toString() => 'SwitchCase()';

  Map<String, Object?> toJson() => {
        'type': 'SwitchCase',
        if (cv != null) 'cv': cv,
        'test': test?.toJson(),
        'consequent': [for (final s in consequent) s.toJson()],
      };

  factory SwitchCase.fromJson(Map<String, Object?> json, [int depth = 0]) {
    final c = json['consequent'];
    if (c is! List) {
      throw AstFormatException(
          'expected array consequent in SwitchCase, got \${describeJson(c)}');
    }
    return SwitchCase(
      cv: optCv(json),
      test: optExpr(json, 'test', depth),
      consequent: [for (final e in c) Statement.fromJson(e, depth)],
    );
  }
}

/// `try { … } catch (e) { … } finally { … }`. At least one of
/// `handler` / `finalizer` is present (enforced by the parser, not
/// the AST).
final class TryStatement {
  const TryStatement(
      {this.cv, required this.block, this.handler, this.finalizer});

  final CvId? cv;
  final BlockStatement block;
  final CatchClause? handler;
  final BlockStatement? finalizer;

  bool eqIgnoringCv(TryStatement other) =>
      block.eqIgnoringCv(other.block) &&
      eqOpt(handler, other.handler, (a, b) => a.eqIgnoringCv(b)) &&
      eqOpt(finalizer, other.finalizer, (a, b) => a.eqIgnoringCv(b));

  @override
  bool operator ==(Object other) =>
      other is TryStatement &&
      other.cv == cv &&
      other.block == block &&
      other.handler == handler &&
      other.finalizer == finalizer;

  @override
  int get hashCode => Object.hash(cv, block, handler, finalizer);

  @override
  String toString() => 'TryStatement()';

  Map<String, Object?> toJson() => {
        'type': 'TryStatement',
        if (cv != null) 'cv': cv,
        'block': block.toJson()..remove('type'),
        if (handler != null) 'handler': handler!.toJson(),
        if (finalizer != null) 'finalizer': finalizer!.toJson()..remove('type'),
      };

  factory TryStatement.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      TryStatement(
        cv: optCv(json),
        block: BlockStatement.fromJson(
            asObject(reqField(json, 'block'), 'TryStatement.block'), depth),
        handler: json.containsKey('handler') && json['handler'] != null
            ? CatchClause.fromJson(
                asObject(json['handler'], 'TryStatement.handler'), depth)
            : null,
        finalizer: json.containsKey('finalizer') && json['finalizer'] != null
            ? BlockStatement.fromJson(
                asObject(json['finalizer'], 'TryStatement.finalizer'), depth)
            : null,
      );
}

/// The `catch (param) { body }` arm. `param` is null for the
/// optional-catch-binding form `catch { … }` (ES2019).
final class CatchClause {
  const CatchClause({this.cv, this.param, required this.body});

  final CvId? cv;
  final Identifier? param;
  final BlockStatement body;

  bool eqIgnoringCv(CatchClause other) =>
      eqOpt(param, other.param, (a, b) => a.eqIgnoringCv(b)) &&
      body.eqIgnoringCv(other.body);

  @override
  bool operator ==(Object other) =>
      other is CatchClause &&
      other.cv == cv &&
      other.param == param &&
      other.body == body;

  @override
  int get hashCode => Object.hash(cv, param, body);

  @override
  String toString() => 'CatchClause()';

  Map<String, Object?> toJson() => {
        'type': 'CatchClause',
        if (cv != null) 'cv': cv,
        if (param != null) 'param': param!.toJson()..remove('type'),
        'body': body.toJson()..remove('type'),
      };

  factory CatchClause.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      CatchClause(
        cv: optCv(json),
        param: json.containsKey('param') && json['param'] != null
            ? Identifier.fromJson(
                asObject(json['param'], 'CatchClause.param'), depth)
            : null,
        body: BlockStatement.fromJson(
            asObject(reqField(json, 'body'), 'CatchClause.body'), depth),
      );
}

/// A lone semicolon `;`.
final class EmptyStatement {
  const EmptyStatement({this.cv});

  final CvId? cv;

  bool eqIgnoringCv(EmptyStatement other) => true;

  @override
  bool operator ==(Object other) => other is EmptyStatement && other.cv == cv;

  @override
  int get hashCode => cv.hashCode;

  @override
  String toString() => 'EmptyStatement()';

  Map<String, Object?> toJson() => {
        'type': 'EmptyStatement',
        if (cv != null) 'cv': cv,
      };

  factory EmptyStatement.fromJson(Map<String, Object?> json, [int depth = 0]) =>
      EmptyStatement(cv: optCv(json));
}

/// `debugger;`. Observable (a pass may not drop it for size).
final class DebuggerStatement {
  const DebuggerStatement({this.cv});

  final CvId? cv;

  bool eqIgnoringCv(DebuggerStatement other) => true;

  @override
  bool operator ==(Object other) =>
      other is DebuggerStatement && other.cv == cv;

  @override
  int get hashCode => cv.hashCode;

  @override
  String toString() => 'DebuggerStatement()';

  Map<String, Object?> toJson() => {
        'type': 'DebuggerStatement',
        if (cv != null) 'cv': cv,
      };

  factory DebuggerStatement.fromJson(Map<String, Object?> json,
          [int depth = 0]) =>
      DebuggerStatement(cv: optCv(json));
}

bool _listsEqual<T>(List<T> a, List<T> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}
