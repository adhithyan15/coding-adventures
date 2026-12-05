/// Grammar-driven ISO Prolog parsing with AST lowering to logic terms.
/// Thin glue around [GrammarParser] over the compiled `iso.grammar` tables.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_logic_core/logic_core.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_prolog_lexer/prolog_lexer.dart';

import '_grammar.dart';

/// Recursion-depth cap for the Prolog [GrammarParser] (mirrors the reference
/// `MAX_RULE_DEPTH = 180`, measured ~31% below the native-overflow floor on
/// the nested-compound-term shape; rich grammars cannot use the bare engine
/// default of 128).
const int maxRuleDepth = 180;

/// Builds a [GrammarParser] with the ISO Prolog grammar over the tokens of
/// [source]. Prefer [parseIsoProlog] unless fine-grained control is needed.
GrammarParser createIsoPrologParser(String source) {
  final tokens = tokenizeIsoProlog(source);
  return GrammarParser(
    tokens,
    parserGrammar,
    options: const GrammarParserOptions(maxDepth: maxRuleDepth),
  );
}

/// Tokenizes, parses, and returns the top-level `program` AST node. Throws
/// a [StateError] carrying the reference panic text on tokenize or parse
/// errors; use [createIsoPrologParser] + `parse()` for recoverable errors.
ASTNode parseIsoProlog(String source) {
  final parser = _createParser(source);
  try {
    return parser.parse();
  } on GrammarParseError catch (e) {
    throw StateError('ISO Prolog parse failed: ${e.message}');
  }
}

GrammarParser _createParser(String source) {
  try {
    return createIsoPrologParser(source);
  } on LexerError catch (e) {
    throw StateError('ISO Prolog tokenization failed: $e');
  }
}

/// Tokenizes, parses, and returns the AST, throwing the engine's
/// [GrammarParseError] on syntax errors (and [LexerError] on hostile bytes,
/// where the reference panics) rather than panicking.
ASTNode tryParseIsoProlog(String source) =>
    createIsoPrologParser(source).parse();

/// Lowers a term-rooted grammar AST node into a logic [Term].
///
/// [varMap] keeps named variables consistent within one clause; anonymous
/// variables are always fresh. Unknown rule names get a best-effort lowering
/// of the first term-shaped child.
Term astToTerm(ASTNode node, Map<String, LogicVar> varMap) {
  switch (node.ruleName) {
    case 'term' ||
          'callable_term' ||
          'atom_term' ||
          'number_term' ||
          'string_term' ||
          'callable_goal' ||
          'goal' ||
          'goal_primary':
      return _firstTermChild(node, varMap);
    case 'grouped_goal':
      return _firstTermChild(node, varMap);
    case 'naf_goal':
      return _lowerNaf(node, varMap);
    case 'equality_goal':
      return _lowerEquality(node, varMap);
    case 'variable_term':
      final text = _firstTokenValue(node) ?? '';
      return _lookupOrCreateVar(text, varMap);
    case 'anonymous_term':
      return VarTerm(LogicVar.fresh('_'));
    case 'compound_term':
      return _lowerCompound(node, varMap);
    case 'list_term':
      return _lowerList(node, varMap);
    default:
      return _fallbackLower(node, varMap);
  }
}

/// Alias for [astToTerm] kept for documentation parity.
Term lowerTerm(ASTNode node, Map<String, LogicVar> varMap) =>
    astToTerm(node, varMap);

/// Lowers the first node child (skipping tokens) as a term.
Term _firstTermChild(ASTNode node, Map<String, LogicVar> varMap) {
  for (final child in node.children) {
    if (child is ASTNode) return astToTerm(child, varMap);
  }
  return _fallbackLower(node, varMap);
}

/// Lowers `naf_goal = NAF goal_primary` into the canonical `'\+'(G)`.
Term _lowerNaf(ASTNode node, Map<String, LogicVar> varMap) {
  final inner = _firstTermChild(node, varMap);
  return compound(r'\+', [inner]);
}

/// Lowers `equality_goal = term equality_operator term` using the first and
/// last node children as operands and the operator token (`=` vs `\=`).
Term _lowerEquality(ASTNode node, Map<String, LogicVar> varMap) {
  final nodes = [
    for (final child in node.children)
      if (child is ASTNode) child,
  ];
  final lhs = nodes.isEmpty ? atom('?') : astToTerm(nodes.first, varMap);
  final rhs = nodes.length >= 2 ? astToTerm(nodes.last, varMap) : atom('?');
  var opText = '=';
  for (final child in node.children) {
    if (child is ASTNode && child.ruleName == 'equality_operator') {
      final token = child.token;
      if (token != null) opText = token.value;
    }
  }
  return compound(opText, [lhs, rhs]);
}

/// Lowers `compound_term = atom_token LPAREN [ term_arguments ] RPAREN`.
Term _lowerCompound(ASTNode node, Map<String, LogicVar> varMap) {
  String? functor;
  final args = <Term>[];
  for (final child in node.children) {
    if (child is! ASTNode) continue;
    if (child.ruleName == 'atom_token') {
      functor = child.token?.value ?? _firstTokenValue(child);
    } else if (child.ruleName == 'term_arguments') {
      for (final argChild in child.children) {
        if (argChild is ASTNode && argChild.ruleName == 'term') {
          args.add(astToTerm(argChild, varMap));
        }
      }
    }
  }
  return compound(functor ?? '?', args);
}

/// Lowers `list_term = LBRACKET [ list_body ] RBRACKET` into `'.'/2 + []`
/// cons cells (a `|` tail becomes the final tail directly).
Term _lowerList(ASTNode node, Map<String, LogicVar> varMap) {
  final items = <Term>[];
  Term? tail;
  var seenBar = false;
  ASTNode? body;
  for (final child in node.children) {
    if (child is ASTNode && child.ruleName == 'list_body') body = child;
  }
  if (body != null) {
    for (final child in body.children) {
      if (child is ASTNode && child.ruleName == 'term') {
        final lowered = astToTerm(child, varMap);
        if (seenBar) {
          tail = lowered;
        } else {
          items.add(lowered);
        }
      } else if (child is Token && child.value == '|') {
        seenBar = true;
      }
    }
  }
  var acc = tail ?? atom('[]');
  for (var i = items.length - 1; i >= 0; i--) {
    acc = compound('.', [items[i], acc]);
  }
  return acc;
}

/// Best-effort lowering: first node child, else the first token decoded
/// directly, else `?`.
Term _fallbackLower(ASTNode node, Map<String, LogicVar> varMap) {
  for (final child in node.children) {
    if (child is ASTNode) return astToTerm(child, varMap);
  }
  if (node.children.isNotEmpty && node.children.first is Token) {
    return _tokenToTerm(node.children.first as Token, varMap);
  }
  return atom('?');
}

/// Decodes a leaf token by its effective type name (the Dart lexer carries
/// grammar rule names in `type` directly).
Term _tokenToTerm(Token tok, Map<String, LogicVar> varMap) {
  switch (tok.type) {
    case 'ATOM':
      return atom(tok.value);
    case 'VARIABLE':
      return _lookupOrCreateVar(tok.value, varMap);
    case 'ANON_VAR':
      return VarTerm(LogicVar.fresh('_'));
    case 'INTEGER':
      return intTerm(int.tryParse(tok.value) ?? 0);
    case 'FLOAT':
      return float(double.tryParse(tok.value) ?? 0.0);
    case 'STRING':
      final raw = tok.value;
      final stripped =
          raw.startsWith('"') && raw.endsWith('"') && raw.length >= 2
              ? raw.substring(1, raw.length - 1)
              : raw;
      return string(stripped);
    default:
      return atom(tok.value);
  }
}

Term _lookupOrCreateVar(String name, Map<String, LogicVar> varMap) =>
    VarTerm(varMap.putIfAbsent(name, () => LogicVar.fresh(name)));

String? _firstTokenValue(ASTNode node) {
  for (final child in node.children) {
    if (child is Token) return child.value;
    if (child is ASTNode) {
      final found = _firstTokenValue(child);
      if (found != null) return found;
    }
  }
  return null;
}

/// A single top-level Prolog item, ready for a knowledge base.
sealed class ProgramItem {
  const ProgramItem();
}

/// A fact: a head term with no body.
final class FactItem extends ProgramItem {
  const FactItem(this.term);

  final Term term;

  @override
  bool operator ==(Object other) => other is FactItem && other.term == term;

  @override
  int get hashCode => Object.hash(0xfac7, term);
}

/// A rule: head `:-` body conjunction.
final class RuleItem extends ProgramItem {
  const RuleItem(this.head, this.body);

  final Term head;
  final List<Term> body;

  @override
  bool operator ==(Object other) =>
      other is RuleItem && other.head == head && _termsEqual(other.body, body);

  @override
  int get hashCode => Object.hash(0x201e, head, Object.hashAll(body));
}

/// A top-level query: `?-` body.
final class QueryItem extends ProgramItem {
  const QueryItem(this.goals);

  final List<Term> goals;

  @override
  bool operator ==(Object other) =>
      other is QueryItem && _termsEqual(other.goals, goals);

  @override
  int get hashCode => Object.hash(0x9e7, Object.hashAll(goals));
}

/// A ProbLog probabilistic fact `p :: head` (probability parsed verbatim;
/// the loader range-checks `[0, 1]`).
final class ProbabilisticFactItem extends ProgramItem {
  const ProbabilisticFactItem(this.term, this.probability);

  final Term term;
  final double probability;

  @override
  bool operator ==(Object other) =>
      other is ProbabilisticFactItem &&
      other.term == term &&
      other.probability == probability;

  @override
  int get hashCode => Object.hash(0x90b, term, probability);
}

/// A ProbLog probabilistic rule `p :: head :- body`.
final class ProbabilisticRuleItem extends ProgramItem {
  const ProbabilisticRuleItem(this.head, this.body, this.probability);

  final Term head;
  final List<Term> body;
  final double probability;

  @override
  bool operator ==(Object other) =>
      other is ProbabilisticRuleItem &&
      other.head == head &&
      _termsEqual(other.body, body) &&
      other.probability == probability;

  @override
  int get hashCode =>
      Object.hash(0x902e, head, Object.hashAll(body), probability);
}

bool _termsEqual(List<Term> a, List<Term> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// Walks a parsed `program` AST, returning one [ProgramItem] per top-level
/// statement in source order. Each item gets its own variable map
/// (clause-local identity, as Prolog requires).
List<ProgramItem> collectClausesAndQueries(ASTNode program) {
  final items = <ProgramItem>[];
  for (final child in program.children) {
    if (child is! ASTNode || child.ruleName != 'statement') continue;
    for (final stmtChild in child.children) {
      if (stmtChild is ASTNode) {
        items.add(_lowerStatement(stmtChild));
        break;
      }
    }
  }
  return items;
}

ProgramItem _lowerStatement(ASTNode stmt) {
  final varMap = <String, LogicVar>{};
  switch (stmt.ruleName) {
    case 'fact_statement':
      return FactItem(_firstTermChild(stmt, varMap));
    case 'rule_statement':
      final nodes = [
        for (final child in stmt.children)
          if (child is ASTNode) child,
      ];
      final head = nodes.isEmpty ? atom('?') : astToTerm(nodes.first, varMap);
      final body =
          nodes.length >= 2 ? _goalToConjunction(nodes[1], varMap) : <Term>[];
      return RuleItem(head, body);
    case 'query_statement':
      ASTNode? goal;
      for (final child in stmt.children) {
        if (child is ASTNode && child.ruleName == 'goal') goal = child;
      }
      return QueryItem(
          goal == null ? <Term>[] : _goalToConjunction(goal, varMap));
    case 'probabilistic_fact_statement':
      final nodes = [
        for (final child in stmt.children)
          if (child is ASTNode) child,
      ];
      final probability = _findProbability(nodes);
      Term? term;
      for (final n in nodes) {
        if (n.ruleName == 'callable_term') term = astToTerm(n, varMap);
      }
      return ProbabilisticFactItem(term ?? atom('?'), probability);
    case 'probabilistic_rule_statement':
      final nodes = [
        for (final child in stmt.children)
          if (child is ASTNode) child,
      ];
      final probability = _findProbability(nodes);
      Term? head;
      for (final n in nodes) {
        if (n.ruleName == 'callable_term') head = astToTerm(n, varMap);
      }
      List<Term> body = const [];
      for (final n in nodes) {
        if (n.ruleName == 'goal') body = _goalToConjunction(n, varMap);
      }
      return ProbabilisticRuleItem(head ?? atom('?'), body, probability);
    default:
      // dcg_statement and future shapes lower as their head term for now.
      return FactItem(_firstTermChild(stmt, varMap));
  }
}

double _findProbability(List<ASTNode> nodes) {
  for (final n in nodes) {
    if (n.ruleName == 'probability') {
      final extracted = _extractProbability(n);
      if (extracted != null) return extracted;
    }
  }
  return 0.0;
}

/// Pulls a probability literal from a `probability` node (`FLOAT | INTEGER`
/// leaf text parsed as f64); `null` when malformed.
double? _extractProbability(ASTNode node) {
  for (final child in node.children) {
    if (child is Token) {
      final parsed = double.tryParse(child.value);
      if (parsed != null) return parsed;
    }
  }
  return null;
}

/// Flattens a goal into its conjunction chain (canonical
/// conjunction-only bodies; disjunction branches lower sequentially).
List<Term> _goalToConjunction(ASTNode node, Map<String, LogicVar> varMap) {
  final goals = <Term>[];
  _collectConjunction(node, goals, varMap);
  return goals;
}

void _collectConjunction(
    ASTNode node, List<Term> out, Map<String, LogicVar> varMap) {
  switch (node.ruleName) {
    case 'goal' || 'disjunction' || 'conjunction':
      for (final child in node.children) {
        if (child is ASTNode) _collectConjunction(child, out, varMap);
      }
    case 'goal_primary' ||
          'callable_goal' ||
          'callable_term' ||
          'compound_term' ||
          'atom_term' ||
          'equality_goal' ||
          'grouped_goal':
      out.add(astToTerm(node, varMap));
    default:
      // A CUT token child emits `!`; otherwise recurse into nodes.
      var sawCut = false;
      for (final child in node.children) {
        if (child is Token && child.type == 'CUT') sawCut = true;
      }
      if (sawCut) {
        out.add(atom('!'));
        return;
      }
      for (final child in node.children) {
        if (child is ASTNode) _collectConjunction(child, out, varMap);
      }
  }
}
