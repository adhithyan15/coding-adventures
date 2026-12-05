/// Mirrors of the reference `ruby-parser` unit suite, part 7:
/// block-pass and forward-all args, super, yield.
library;

import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

import 'ruby_parser_test.dart' as p1;
import 'ruby_parser_classes_test.dart' as p2 show treeHasTokenValue;

void main() {
  group('phase 22a dot splat', () {
    test('parse double splat in dot call', () {
      // Phase 22a (coverage) — `obj.merge(**opts)`: the
      // double-splat rides through a `dot_call` argument list.
      final ast = parseRuby('obj.merge(**opts)');
      final dot = p1.findDescendant(ast, 'dot_call');
      expect(dot, isNotNull, reason: 'expected dot_call');
      final callArg = p1.findDescendant(dot!, 'call_arg');
      expect(callArg, isNotNull, reason: 'expected call_arg inside dot_call');
      expect(p2.treeHasTokenValue(callArg!, '**'), isTrue,
          reason: 'expected `**` in dot_call arg');
      expect(p2.treeHasTokenValue(callArg, 'opts'), isTrue,
          reason: 'expected `opts` name');
    });
  });

  group('phase 22b block pass', () {
    test('parse block pass call arg', () {
      // Phase 22b — `f(&blk)`: a block-pass argument.
      final ast = parseRuby('f(&blk)');
      final call = p1.findDescendant(ast, 'method_call');
      expect(call, isNotNull, reason: 'expected method_call');
      expect(p1.countChildRule(call!, 'call_arg'), equals(1),
          reason: 'expected exactly 1 call_arg');
      final callArg = p1.findDescendant(ast, 'call_arg');
      expect(callArg, isNotNull, reason: 'expected call_arg');
      expect(p2.treeHasTokenValue(callArg!, '&'), isTrue,
          reason: 'expected `&` prefix');
      expect(p2.treeHasTokenValue(callArg, 'blk'), isTrue,
          reason: 'expected `blk` name');
    });

    test('parse block pass after positional', () {
      // Phase 22b — `f(1, &blk)`: a positional arg followed by a
      // block-pass (two call_args total).
      final ast = parseRuby('f(1, &blk)');
      final call = p1.findDescendant(ast, 'method_call');
      expect(call, isNotNull, reason: 'expected method_call');
      expect(p1.countChildRule(call!, 'call_arg'), equals(2),
          reason: 'expected 2 call_args');
      expect(p2.treeHasTokenValue(call, '&'), isTrue,
          reason: 'expected `&` somewhere in the call');
      expect(p2.treeHasTokenValue(call, 'blk'), isTrue,
          reason: 'expected `blk` name');
    });

    test('parse block pass in dot call', () {
      // Phase 22b — `arr.each(&blk)`: the block-pass rides through
      // a `dot_call` argument list.
      final ast = parseRuby('arr.each(&blk)');
      final dot = p1.findDescendant(ast, 'dot_call');
      expect(dot, isNotNull, reason: 'expected dot_call');
      final callArg = p1.findDescendant(dot!, 'call_arg');
      expect(callArg, isNotNull, reason: 'expected call_arg inside dot_call');
      expect(p2.treeHasTokenValue(callArg!, '&'), isTrue,
          reason: 'expected `&` in dot_call arg');
      expect(p2.treeHasTokenValue(callArg, 'blk'), isTrue,
          reason: 'expected `blk` name');
    });
  });

  group('phase 22c forward all', () {
    test('parse forward all call arg', () {
      // Phase 22c — `n(...)`: forward-all argument.
      final ast = parseRuby('n(...)');
      final call = p1.findDescendant(ast, 'method_call');
      expect(call, isNotNull, reason: 'expected method_call');
      expect(p1.countChildRule(call!, 'call_arg'), equals(1),
          reason: 'expected exactly 1 call_arg');
      final callArg = p1.findDescendant(ast, 'call_arg');
      expect(callArg, isNotNull, reason: 'expected call_arg');
      expect(p2.treeHasTokenValue(callArg!, '...'), isTrue,
          reason: 'expected `...` forward token');
    });

    test('parse forward all param', () {
      // Phase 22c — `def m(...)`: forward-all parameter
      // declaration. The bare `...` matches the new whole-`params`
      // alternative.
      final ast = parseRuby('def m(...)\n  puts(1)\nend');
      final params = p1.findDescendant(ast, 'params');
      expect(params, isNotNull, reason: 'expected params');
      expect(p2.treeHasTokenValue(params!, '...'), isTrue,
          reason: 'expected `...` in params');
      // No `param` subnode is produced for the bare forward form.
      expect(p1.countChildRule(params, 'param'), equals(0),
          reason: 'bare `...` params must have 0 `param` nodes');
    });

    test('parse forward all roundtrip', () {
      // Phase 22c — the canonical forwarding shape:
      //   def m(...)
      //     n(...)
      //   end
      // Both the param decl and the inner forwarding call must parse.
      final ast = parseRuby('def m(...)\n  n(...)\nend');
      final params = p1.findDescendant(ast, 'params');
      expect(params, isNotNull, reason: 'expected params');
      expect(p2.treeHasTokenValue(params!, '...'), isTrue,
          reason: 'expected `...` in params');
      final call = p1.findDescendant(ast, 'method_call');
      expect(call, isNotNull, reason: 'expected inner method_call');
      final callArg = p1.findDescendant(call!, 'call_arg');
      expect(callArg, isNotNull, reason: 'expected forwarding call_arg');
      expect(p2.treeHasTokenValue(callArg!, '...'), isTrue,
          reason: 'expected `...` in inner call');
    });

    test('parse beginless range arg still parses', () {
      // Phase 22c regression — `m(...5)`: a beginless
      // EXCLUSIVE-range argument must STILL parse as a range (not
      // as forward-all). The `...` token lives nested in the
      // call_arg's expression subtree, and a `range` node exists.
      final ast = parseRuby('m(...5)');
      final callArg = p1.findDescendant(ast, 'call_arg');
      expect(callArg, isNotNull, reason: 'expected call_arg');
      expect(p1.findDescendant(callArg!, 'range'), isNotNull,
          reason: 'expected a range node for the beginless-range argument');
      expect(p2.treeHasTokenValue(callArg, '5'), isTrue,
          reason: 'expected range endpoint `5`');
    });
  });

  group('phase 22d super', () {
    test('parse super bare', () {
      // Phase 22d / Issue #59 — bare `super` (zsuper): no
      // argument list, NO `super_args` child (the absence marks it
      // as implicit-forward zsuper).
      final ast = parseRuby('super');
      final sup = p1.findDescendant(ast, 'super_expr');
      expect(sup, isNotNull, reason: 'expected super_expr');
      expect(p2.treeHasTokenValue(sup!, 'super'), isTrue,
          reason: 'expected `super` keyword');
      expect(p1.findDescendant(sup, 'super_args'), isNull,
          reason: 'bare super must have NO super_args node');
    });

    test('parse super empty parens', () {
      // Phase 22d / Issue #59 — `super()`: explicit empty arg
      // list. A `super_args` node IS present (with zero `call_arg`
      // children), distinguishing it from bare zsuper.
      final ast = parseRuby('super()');
      final sup = p1.findDescendant(ast, 'super_expr');
      expect(sup, isNotNull, reason: 'expected super_expr');
      final args = p1.findDescendant(sup!, 'super_args');
      expect(args, isNotNull, reason: 'expected super_args node');
      expect(p1.countChildRule(args!, 'call_arg'), equals(0),
          reason: 'super() must have 0 call_args');
    });

    test('parse super with args', () {
      // Phase 22d / Issue #59 — `super(x, y)`: explicit args.
      // `super_args` holds two `call_arg` children.
      final ast = parseRuby('super(x, y)');
      final sup = p1.findDescendant(ast, 'super_expr');
      expect(sup, isNotNull, reason: 'expected super_expr');
      final args = p1.findDescendant(sup!, 'super_args');
      expect(args, isNotNull, reason: 'expected super_args node');
      expect(p1.countChildRule(args!, 'call_arg'), equals(2),
          reason: 'super(x, y) must have 2 call_args');
      expect(p2.treeHasTokenValue(sup, 'x'), isTrue);
      expect(p2.treeHasTokenValue(sup, 'y'), isTrue);
    });

    test('parse binary star still parses as expression', () {
      // Regression: `a * b` as a statement must still parse as a
      // bare expression-stmt with binary `*`, NOT as `a(splat b)`.
      final ast = parseRuby('a * b');
      // No call_arg node should appear in the AST.
      expect(p1.findDescendant(ast, 'call_arg'), isNull,
          reason: 'binary `a * b` must NOT produce a call_arg');
      // A term node containing the `*` should exist.
      final term = p1.findDescendant(ast, 'term');
      expect(term, isNotNull, reason: 'expected term node');
      expect(p2.treeHasTokenValue(term!, '*'), isTrue,
          reason: 'expected binary `*` in term');
    });
  });

  group('phase 6t yield', () {
    test('parse bare yield', () {
      // `yield` alone — no args.
      final ast = parseRuby('yield');
      final y = p1.findDescendant(ast, 'yield_statement');
      expect(y, isNotNull, reason: 'expected yield_statement node');
      // Token "yield" present, no yield_args wrapper.
      expect(p2.treeHasTokenValue(y!, 'yield'), isTrue,
          reason: 'expected `yield` keyword');
      expect(p1.findDescendant(y, 'yield_args'), isNull,
          reason: 'bare `yield` should not produce a yield_args wrapper');
      expect(p1.findDescendant(y, 'call_arg'), isNull,
          reason: 'bare `yield` should not produce a call_arg');
    });

    test('parse yield with paren args', () {
      // `yield(x, y)` — parens-form with two args.
      final ast = parseRuby('yield(x, y)');
      final y = p1.findDescendant(ast, 'yield_statement');
      expect(y, isNotNull, reason: 'expected yield_statement node');
      final ya = p1.findDescendant(y!, 'yield_args');
      expect(ya, isNotNull, reason: 'expected yield_args');
      expect(p1.countChildRule(ya!, 'call_arg'), equals(2),
          reason: 'expected 2 call_args');
    });

    test('parse yield with parenless args', () {
      // `yield x, y` — parenless form.
      final ast = parseRuby('yield x, y');
      final y = p1.findDescendant(ast, 'yield_statement');
      expect(y, isNotNull,
          reason: 'expected yield_statement node for parenless yield');
      final ya = p1.findDescendant(y!, 'yield_args');
      expect(ya, isNotNull, reason: 'expected yield_args');
      expect(p1.countChildRule(ya!, 'call_arg'), equals(2),
          reason: 'expected 2 call_args (parenless)');
      // Regression: NO LPAREN/RPAREN tokens in the args.
      expect(p2.treeHasTokenValue(ya, '('), isFalse,
          reason: 'parenless form must not produce an LPAREN');
    });
  });
}
