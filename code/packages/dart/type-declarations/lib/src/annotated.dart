/// The annotated tree: [AnnotatedNode] and [AnnotatedChild].
library;

import 'declarations.dart';

/// A grammar-shaped tree where every node carries its inferred
/// [KindDecl].
///
/// This is the central compilation artifact produced by a generic
/// type checker. It mirrors the structure of a grammar AST but is a
/// separate type so callers can store annotations without keeping the
/// raw tree alive. Children that were raw tokens are represented as
/// [TokenChild] (text + position only).
final class AnnotatedNode {
  const AnnotatedNode({
    required this.ruleName,
    required this.kind,
    this.children = const [],
    this.startLine,
    this.startColumn,
    this.endLine,
    this.endColumn,
  });

  /// Grammar rule name of this node (e.g., `"apply"`, `"atom"`).
  final String ruleName;

  /// The inferred kind for the *value* this node produces at runtime.
  final KindDecl kind;

  /// Annotated children.
  final List<AnnotatedChild> children;

  /// Source positions, populated from the grammar AST.
  final int? startLine;

  /// Source positions, populated from the grammar AST.
  final int? startColumn;

  /// Source positions, populated from the grammar AST.
  final int? endLine;

  /// Source positions, populated from the grammar AST.
  final int? endColumn;

  /// Return the IIR `type_hint` string for the value this node
  /// produces. Shorthand for `kind.toIirHint()`.
  String iirHint() => kind.toIirHint();

  /// Find the first child [AnnotatedNode] with the given rule name.
  AnnotatedNode? childNode(String rule) {
    for (final c in children) {
      if (c is NodeChild && c.node.ruleName == rule) return c.node;
    }
    return null;
  }

  /// Collect all immediate annotated child nodes (excluding token
  /// leaves).
  List<AnnotatedNode> nodeChildren() => [
        for (final c in children)
          if (c is NodeChild) c.node,
      ];

  /// Source position as a `(line, column)` record, falling back to
  /// `(0, 0)`.
  (int, int) position() => (startLine ?? 0, startColumn ?? 0);

  @override
  bool operator ==(Object other) =>
      other is AnnotatedNode &&
      other.ruleName == ruleName &&
      other.kind == kind &&
      _childrenEqual(other.children, children) &&
      other.startLine == startLine &&
      other.startColumn == startColumn &&
      other.endLine == endLine &&
      other.endColumn == endColumn;

  @override
  int get hashCode => Object.hash(ruleName, kind, Object.hashAll(children),
      startLine, startColumn, endLine, endColumn);

  @override
  String toString() =>
      'AnnotatedNode($ruleName, $kind, $children, $startLine:$startColumn-$endLine:$endColumn)';
}

/// One child of an [AnnotatedNode] — either a nested annotated
/// sub-tree or a raw token leaf.
sealed class AnnotatedChild {
  const AnnotatedChild();
}

/// A nested grammar rule that was inferred.
final class NodeChild extends AnnotatedChild {
  const NodeChild(this.node);

  final AnnotatedNode node;

  @override
  bool operator ==(Object other) => other is NodeChild && other.node == node;

  @override
  int get hashCode => node.hashCode;

  @override
  String toString() => 'NodeChild($node)';
}

/// A raw token — punctuation, keywords, or literals that carry no
/// sub-structure.
final class TokenChild extends AnnotatedChild {
  const TokenChild(
      {required this.text, required this.line, required this.column});

  /// The token's text (e.g., `"42"`, `"define"`, `"("`).
  final String text;

  /// Source line (1-indexed).
  final int line;

  /// Source column (1-indexed).
  final int column;

  @override
  bool operator ==(Object other) =>
      other is TokenChild &&
      other.text == text &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode => Object.hash(text, line, column);

  @override
  String toString() => 'TokenChild($text, $line:$column)';
}

bool _childrenEqual(List<AnnotatedChild> a, List<AnnotatedChild> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}
