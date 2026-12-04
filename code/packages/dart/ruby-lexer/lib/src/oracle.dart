/// Parser-feedback contract for disambiguating context-sensitive
/// Ruby constructs.
library;

/// The lexer's view of the parser.
///
/// Implementors maintain whatever scope state they need to answer
/// the queries.
abstract class ParserOracle {
  /// `true` if [name] is currently in scope as a local variable.
  /// Used to disambiguate `f /x/`.
  bool isLocal(String name) => false;

  /// `true` if the lexer is currently inside a `def` body.
  bool inDef() => false;

  /// `true` if the lexer is currently inside a block body.
  bool inBlock() => false;

  /// `true` if the lexer is currently inside a `lambda { ... }`.
  bool inLambda() => false;

  /// `true` if the lexer is currently inside a class body.
  bool inClassBody() => false;
}

/// The default oracle: nothing is ever a local.
class NoLocals implements ParserOracle {
  const NoLocals();

  @override
  bool isLocal(String name) => false;

  @override
  bool inDef() => false;

  @override
  bool inBlock() => false;

  @override
  bool inLambda() => false;

  @override
  bool inClassBody() => false;
}

/// A trivial oracle backed by an in-memory set of local-variable names.
class StaticLocals implements ParserOracle {
  StaticLocals() : _locals = <String>{};

  /// Build an oracle preloaded with [locals].
  StaticLocals.withLocals(Iterable<String> locals)
      : _locals = Set<String>.of(locals);

  final Set<String> _locals;

  /// Add [name] to the local set.
  void insert(String name) {
    _locals.add(name);
  }

  @override
  bool isLocal(String name) => _locals.contains(name);

  @override
  bool inDef() => false;

  @override
  bool inBlock() => false;

  @override
  bool inLambda() => false;

  @override
  bool inClassBody() => false;
}
