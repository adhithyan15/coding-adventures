/// Dialect-agnostic IR walker.
///
/// The walker descends an [IRNode] tree and emits source text. It
/// tracks one piece of state — `minPrec`, the minimum precedence the
/// emitted text must have to avoid being parenthesized by its parent.
/// Every dialect hook (operator spellings, brackets, sugar) is consulted
/// via the [Dialect] trait; the walker itself does not know which
/// language it is printing.
library;

import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart';

import 'dialect.dart';

/// A function registered for a custom head.
///
/// Receives the [IRApply] node, the active [Dialect] (for re-using
/// dialect methods), and a `fmt` callback that formats child nodes
/// with no precedence context. Must return the formatted [String].
typedef HeadFormatterFn = String Function(
    IRApply node, Dialect dialect, String Function(IRNode) fmt);

/// Process-global head-formatter registry (Dart is single-threaded
/// per isolate, so no mutex is needed — unlike the reference's
/// `OnceLock<Mutex<…>>`).
final Map<String, HeadFormatterFn> _headFormatters = {};

/// Register a custom head formatter for [headName].
///
/// The formatter is called whenever the walker encounters an [IRApply]
/// whose head is a symbol with the given name. It receives the node,
/// the active dialect, and a `fmt(child)` helper that formats children
/// with no precedence context; the formatter is responsible for any
/// nesting logic. It must return a [String].
void registerHeadFormatter(String headName, HeadFormatterFn formatter) {
  _headFormatters[headName] = formatter;
}

/// Remove the formatter registered for [headName], if any.
///
/// After this call the head falls back to function-call form.
/// Mostly used in tests to restore a clean state.
void unregisterHeadFormatter(String headName) {
  _headFormatters.remove(headName);
}

/// Format [node] as source text in the given [dialect].
String pretty(IRNode node, Dialect dialect) => formatNode(node, dialect, 0);

/// Core recursive formatter. `minPrec` is the minimum precedence the
/// result must have to avoid being wrapped in parentheses by the caller.
String formatNode(IRNode node, Dialect dialect, int minPrec) {
  switch (node) {
    case IntegerNode(:final value):
      return _formatInteger(value, dialect, minPrec);
    case RationalNode(:final numer, :final denom):
      return _formatRational(numer, denom, dialect, minPrec);
    case FloatNode(:final value):
      return _formatFloat(value, dialect, minPrec);
    case StrNode(:final value):
      return dialect.formatString(value);
    case SymbolNode(:final name):
      return dialect.formatSymbol(name);
    case ApplyNode(:final apply):
      return _formatApply(apply, dialect, minPrec);
  }
}

/// Format an `Integer` node.
///
/// Negative literals need parens when they appear inside a tighter-binding
/// operator context. Example: `2^(-3)` — without parens the caret would
/// bind to just `3`, not `-3`.
String _formatInteger(int value, Dialect dialect, int minPrec) {
  final text = dialect.formatInteger(value);
  if (value < 0 && minPrec > 0) {
    return '($text)';
  }
  return text;
}

/// Format a `Rational` node.
///
/// Rationals always contain a `/` in their textual form; negative
/// numerators add a leading minus. Both cases need parenthesisation in
/// non-zero precedence contexts.
String _formatRational(int numer, int denom, Dialect dialect, int minPrec) {
  final text = dialect.formatRational(numer, denom);
  // Wrap if: numerator negative OR text contains "/" (i.e. not reduced
  // to an integer), AND we are inside a tighter-binding context.
  if ((numer < 0 || text.contains('/')) && minPrec > 0) {
    return '($text)';
  }
  return text;
}

/// Format a `Float` node.
///
/// Negative floats need parens in the same situations as negative integers.
String _formatFloat(double value, Dialect dialect, int minPrec) {
  final text = dialect.formatFloat(value);
  if (value < 0.0 && minPrec > 0) {
    return '($text)';
  }
  return text;
}

/// Format an `IRApply` node.
///
/// This is the heart of the walker — it implements the 6-step dispatch:
/// sugar, head formatter, list, unary op, binary/n-ary op, call form.
String _formatApply(IRApply node, Dialect dialect, int minPrec) {
  // ---- Step 1: Sugar -------------------------------------------------------
  // Ask the dialect if it wants to rewrite this node. If so, format the
  // rewritten node recursively. The recursive call may trigger further sugar.
  final sugared = dialect.trySugar(node);
  if (sugared != null) {
    return formatNode(sugared, dialect, minPrec);
  }

  // Extract the head name (if the head is a Symbol — it usually is).
  final head = node.head;
  final headName = head is SymbolNode ? head.name : null;

  // ---- Step 2: Custom head formatter -------------------------------------
  if (headName != null) {
    final formatter = _headFormatters[headName];
    if (formatter != null) {
      return formatter(node, dialect, (child) => formatNode(child, dialect, 0));
    }
  }

  // ---- Step 3: List literal -----------------------------------------------
  if (headName == 'List') {
    return _formatList(node, dialect);
  }

  // ---- Step 4: Unary op ---------------------------------------------------
  // Only triggered for nodes with exactly 1 argument.
  if (headName != null && node.args.length == 1) {
    final opText = dialect.unaryOp(headName);
    if (opText != null) {
      final prec = dialect.precedence(headName);
      final inner = formatNode(node.args[0], dialect, prec);
      return _wrapIfNeeded('$opText$inner', prec, minPrec);
    }
  }

  // ---- Step 5: Binary / n-ary op ------------------------------------------
  // Triggered for nodes with 2 or more arguments when the head has an
  // infix spelling.
  if (headName != null && node.args.length >= 2) {
    final opText = dialect.binaryOp(headName);
    if (opText != null) {
      final prec = dialect.precedence(headName);
      final rightAssoc = dialect.isRightAssociative(headName);
      final n = node.args.length;

      // Associativity and parenthesisation:
      //
      //  Left-assoc (e.g. Sub, Add):
      //    - i > 0  (non-first args) → child_prec = prec + 1
      //    This ensures `a - (b - c)` gets parens; `a - b - c`
      //    (left parse) does not.
      //
      //  Right-assoc (e.g. Pow):
      //    - i < n-1 (non-last args) → child_prec = prec + 1
      //    This ensures `(a^b)^c` gets parens; `a^(b^c)`
      //    (right parse) does not.
      final parts = <String>[];
      for (var i = 0; i < n; i++) {
        final childPrec = (rightAssoc && i < n - 1) || (!rightAssoc && i > 0)
            ? prec + 1
            : prec;
        parts.add(formatNode(node.args[i], dialect, childPrec));
      }
      return _wrapIfNeeded(parts.join(opText), prec, minPrec);
    }
  }

  // ---- Step 6: Function-call form -----------------------------------------
  return _formatCall(node, dialect);
}

/// Emit a list literal: `[a, b, c]` (or `{a, b, c}` in Mathematica).
String _formatList(IRApply node, Dialect dialect) {
  final (open, close) = dialect.listBrackets();
  final args = node.args.map((a) => formatNode(a, dialect, 0)).join(', ');
  return '$open$args$close';
}

/// Emit a function-call expression: `name(arg, arg, …)`.
///
/// If the head is not a plain symbol (higher-order call), format the head
/// itself at atom precedence so it gets wrapped if needed.
String _formatCall(IRApply node, Dialect dialect) {
  final head = node.head;
  final name = head is SymbolNode
      ? dialect.functionName(head.name)
      : formatNode(head, dialect, precAtom);
  final (open, close) = dialect.callBrackets();
  final args = node.args.map((a) => formatNode(a, dialect, 0)).join(', ');
  return '$name$open$args$close';
}

/// Wrap [text] in parentheses iff the node's own precedence [prec] is
/// strictly less than the surrounding context's minimum [minPrec].
///
/// A node with `prec < minPrec` would be misread by the parser without
/// explicit grouping. A node with `prec >= minPrec` is already tight
/// enough on its own.
String _wrapIfNeeded(String text, int prec, int minPrec) =>
    prec < minPrec ? '($text)' : text;
