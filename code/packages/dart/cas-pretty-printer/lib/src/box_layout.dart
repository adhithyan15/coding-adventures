/// Two-dimensional text box layout for CAS pretty printing.
///
/// A [LayoutBox] is a rectangular region of text with a baseline row.
/// Horizontal composition aligns baselines, which lets fractions,
/// powers, roots, and plain atoms sit together in one expression.
library;

import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart';

import 'dialect.dart';
import 'walker.dart';

/// A rectangular text region with a mathematical baseline row.
class LayoutBox {
  /// Construct a box from text rows and a baseline.
  LayoutBox(this.lines, this.baseline);

  /// Text rows in top-to-bottom order.
  final List<String> lines;

  /// Zero-based row index used for horizontal baseline alignment.
  final int baseline;

  /// Width of the widest row (in Unicode scalar values).
  int width() {
    var w = 0;
    for (final line in lines) {
      final n = line.runes.length;
      if (n > w) {
        w = n;
      }
    }
    return w;
  }

  /// Number of rows.
  int height() => lines.length;

  /// Render rows as a single newline-delimited string.
  String render() => lines.join('\n');

  /// Return a copy with every row padded to [target] character cells.
  LayoutBox padWidth(int target, Align align) {
    if (target <= width()) {
      return LayoutBox(List.of(lines), baseline);
    }

    final out = <String>[];
    for (final line in lines) {
      final pad = target - line.runes.length;
      switch (align) {
        case Align.center:
          final left = pad ~/ 2;
          final right = pad - left;
          out.add('${' ' * left}$line${' ' * right}');
        case Align.left:
          out.add('$line${' ' * pad}');
        case Align.right:
          out.add('${' ' * pad}$line');
      }
    }
    return LayoutBox(out, baseline);
  }

  @override
  bool operator ==(Object other) =>
      other is LayoutBox &&
      _listEquals(other.lines, lines) &&
      other.baseline == baseline;

  @override
  int get hashCode => Object.hash(Object.hashAll(lines), baseline);

  @override
  String toString() => 'LayoutBox($lines, $baseline)';
}

bool _listEquals(List<String> a, List<String> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// Horizontal alignment used by [LayoutBox.padWidth].
enum Align {
  center,
  left,
  right,
}

/// Create a single-line atom box.
LayoutBox atom(String text) => LayoutBox([text], 0);

/// Align boxes on their baselines and concatenate them horizontally.
LayoutBox hbox(List<LayoutBox> boxes, String sep) {
  if (boxes.isEmpty) {
    return atom('');
  }

  var baseline = 0;
  for (final b in boxes) {
    if (b.baseline > baseline) {
      baseline = b.baseline;
    }
  }
  var maxBelow = 0;
  for (final b in boxes) {
    final below = b.height() - b.baseline - 1;
    if (below > maxBelow) {
      maxBelow = below;
    }
  }
  final totalHeight = baseline + 1 + maxBelow;

  final padded = <List<String>>[];
  for (final b in boxes) {
    final above = baseline - b.baseline;
    final below = totalHeight - b.height() - above;
    final empty = ' ' * b.width();
    final rows = <String>[];
    for (var i = 0; i < above; i++) {
      rows.add(empty);
    }
    rows.addAll(b.lines);
    for (var i = 0; i < below; i++) {
      rows.add(empty);
    }
    padded.add(rows);
  }

  final lines = <String>[];
  for (var row = 0; row < totalHeight; row++) {
    lines.add(padded.map((boxRows) => boxRows[row]).join(sep));
  }
  return LayoutBox(lines, baseline);
}

/// Stack boxes vertically, centered to the widest box.
LayoutBox vbox(List<LayoutBox> boxes) {
  if (boxes.isEmpty) {
    return atom('');
  }

  var width = 0;
  for (final b in boxes) {
    final w = b.width();
    if (w > width) {
      width = w;
    }
  }
  final lines = <String>[];
  for (final b in boxes) {
    lines.addAll(b.padWidth(width, Align.center).lines);
  }
  final baseline = lines.length ~/ 2;
  return LayoutBox(lines, baseline);
}

/// Format [node] as a multi-line 2D string.
String pretty2d(IRNode node, Dialect dialect) =>
    _buildBox(node, dialect).render();

LayoutBox _buildBox(IRNode node, Dialect dialect) {
  switch (node) {
    case IntegerNode(:final value):
      return atom(dialect.formatInteger(value));
    case RationalNode(:final numer, :final denom):
      return atom(dialect.formatRational(numer, denom));
    case FloatNode(:final value):
      return atom(dialect.formatFloat(value));
    case StrNode(:final value):
      return atom(dialect.formatString(value));
    case SymbolNode(:final name):
      return atom(dialect.formatSymbol(name));
    case ApplyNode(:final apply):
      return _buildApplyBox(apply, dialect);
  }
}

LayoutBox _buildApplyBox(IRApply node, Dialect dialect) {
  final sugared = dialect.trySugar(node);
  if (sugared != null) {
    return _buildBox(sugared, dialect);
  }

  final head = node.head;
  final headName = head is SymbolNode ? head.name : null;
  final args = node.args;

  if (headName == 'Neg' && args.length == 1) {
    return _negBox(_buildBox(args[0], dialect));
  }
  if (headName == 'Div' && args.length == 2) {
    return _divBox(_buildBox(args[0], dialect), _buildBox(args[1], dialect));
  }
  if (headName == 'Pow' && args.length == 2) {
    return _powBox(_buildBox(args[0], dialect), _buildBox(args[1], dialect));
  }
  if (headName == 'Sqrt' && args.length == 1) {
    return _sqrtBox(_buildBox(args[0], dialect));
  }
  if (headName == 'Add' && args.length >= 2) {
    return _infixBox(args, ' + ', dialect);
  }
  if (headName == 'Sub' && args.length == 2) {
    return hbox(
      [
        _buildBox(args[0], dialect),
        atom(' - '),
        _buildBox(args[1], dialect),
      ],
      '',
    );
  }
  if (headName == 'Mul' && args.length >= 2) {
    return _infixBox(args, '*', dialect);
  }
  if (headName == 'List') {
    return _listBox(args, dialect);
  }
  return atom(formatNode(ApplyNode(node), dialect, 0));
}

LayoutBox _negBox(LayoutBox inner) {
  final lines = <String>[];
  for (var i = 0; i < inner.lines.length; i++) {
    final line = inner.lines[i];
    if (i == inner.baseline) {
      lines.add('-$line');
    } else {
      lines.add(' $line');
    }
  }
  return LayoutBox(lines, inner.baseline);
}

LayoutBox _divBox(LayoutBox num, LayoutBox den) {
  var width = num.width();
  final dw = den.width();
  if (dw > width) {
    width = dw;
  }
  width += 2;
  final numPadded = num.padWidth(width, Align.center);
  final denPadded = den.padWidth(width, Align.center);
  final lines = List.of(numPadded.lines);
  final baseline = lines.length;
  lines.add('\u2500' * width);
  lines.addAll(denPadded.lines);
  return LayoutBox(lines, baseline);
}

LayoutBox _powBox(LayoutBox base, LayoutBox exp) {
  final baseBlank = ' ' * base.width();
  final expBlank = ' ' * exp.width();
  final lines = <String>[];

  for (final line in exp.lines) {
    lines.add('$baseBlank${_padRight(line, exp.width())}');
  }
  for (final line in base.lines) {
    lines.add('${_padRight(line, base.width())}$expBlank');
  }
  return LayoutBox(lines, exp.height() + base.baseline);
}

LayoutBox _sqrtBox(LayoutBox arg) {
  final argWidth = arg.width();
  final innerWidth = argWidth + 2;
  final lines = <String>[];

  lines.add('  \u250c${'\u2500' * innerWidth}\u2510');
  for (var i = 0; i < arg.lines.length; i++) {
    final line = arg.lines[i];
    final prefix = i == arg.baseline ? '\u221a \u2502' : '  \u2502';
    lines.add('$prefix ${_padRight(line, argWidth)} \u2502');
  }
  return LayoutBox(lines, 1 + arg.baseline);
}

LayoutBox _infixBox(List<IRNode> args, String sep, Dialect dialect) {
  final parts = <LayoutBox>[];
  for (var i = 0; i < args.length; i++) {
    if (i > 0) {
      parts.add(atom(sep));
    }
    parts.add(_buildBox(args[i], dialect));
  }
  return hbox(parts, '');
}

LayoutBox _listBox(List<IRNode> args, Dialect dialect) {
  final (open, close) = dialect.listBrackets();
  if (args.isEmpty) {
    return atom('$open$close');
  }

  final parts = <LayoutBox>[];
  for (var i = 0; i < args.length; i++) {
    if (i > 0) {
      parts.add(atom(', '));
    }
    parts.add(_buildBox(args[i], dialect));
  }
  return hbox([atom(open), hbox(parts, ''), atom(close)], '');
}

String _padRight(String line, int width) {
  // Both callers pass a box's own width (its maximum line width),
  // so `pad` is always >= 0 — and in fact always 0, because every
  // box this module builds has uniform line lengths (atoms,
  // padded joins). The interpolation covers all cases with no
  // branch; the reference's early return is subsumed by it.
  final pad = width - line.runes.length;
  return '$line${' ' * pad}';
}
