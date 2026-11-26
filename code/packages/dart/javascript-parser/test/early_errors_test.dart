/// Mirror of the reference crate's `early_errors.rs` test module.
library;

import 'package:coding_adventures_javascript_parser/javascript_parser.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:test/test.dart';

bool ok(String src) {
  try {
    parseJavascriptTyped(src, EsVersion.es2025);
    return true;
  } catch (_) {
    return false;
  }
}

void main() {
  test('duplicate_lexical_names_in_a_block_are_errors', () {
    expect(ok('{ let f; let f; }'), isFalse);
    expect(ok('{ let f; async function f(){} }'), isFalse);
    expect(ok('{ class f {} function f(){} }'), isFalse);
    expect(ok('{ const f = 1; function* f(){} }'), isFalse);
    expect(ok('{ let [a, {b: f}] = x; let f; }'), isFalse);
  });

  test('a_name_both_lexical_and_var_is_an_error', () {
    expect(ok('{ async function f(){}; var f; }'), isFalse);
    expect(ok('{ let f; { var f; } }'), isFalse);
    expect(ok('{ function f(){} for (var f in o); }'), isFalse);
    expect(ok('function x(){ { class f {} var f; } }'), isFalse);
    expect(ok('class C { static { let f; var f; } }'), isFalse);
    expect(ok('class C { static { function f(){} var f; } }'), isFalse);
  });

  test('switch_clauses_share_one_scope', () {
    expect(ok('switch (0) { case 1: let f; default: async function f(){} }'),
        isFalse);
    expect(ok('switch (0) { case 1: let f; case 2: var f; }'), isFalse);
    expect(ok('switch (0) { case 1: let f; } switch (0) { case 1: let f; }'),
        isTrue);
  });

  test('annex_b_allows_duplicate_plain_functions_in_sloppy_code_only', () {
    expect(ok('{ function f(){} function f(){} }'), isTrue);
    expect(ok('\'use strict\'; { function f(){} function f(){} }'), isFalse);
    expect(
        ok('function g(){ \'use strict\'; { function f(){} function f(){} } }'),
        isFalse);
    expect(ok('class C { m(){ { function f(){} function f(){} } } }'), isFalse);
    expect(ok('class C { static { function f(){} function f(){} } }'), isFalse);
    // Async functions and generators never qualify.
    expect(ok('{ async function f(){} async function f(){} }'), isFalse);
  });

  test('valid_programs_are_untouched', () {
    expect(ok('{ let a; { let a; } }'), isTrue);
    expect(ok('{ var a; var a; }'), isTrue);
    expect(ok('{ let f; } var f;'), isTrue);
    expect(ok('{ let f; function g(){ var f; } }'), isTrue);
    expect(ok('{ let f; (function(){ var f; }); }'), isTrue);
    expect(ok('{ let f; x = () => { var f; }; }'), isTrue);
    expect(ok('{ let {a: b} = o; var a; }'), isTrue);
    expect(ok('{ let [a = f] = o; var f; }'), isTrue);
    expect(ok('{ function f(){} } { function f(){} }'), isTrue);
    expect(ok('var f; function f(){}'), isTrue);
    // A var in a sibling or already-closed scope doesn't clash.
    expect(ok('{ { let f; } var f; }'), isTrue);
    expect(ok('{ var f; { let f; } }'), isTrue);
    // A class field's or static block's var scope is its own.
    expect(
        ok('{ let f; class C { static { var f; } m(){ var f; } } }'), isTrue);
    expect(
        ok('class C { static { function f(){} } static { function f(){} } }'),
        isTrue);
  });

  test('object_methods_are_var_boundaries_in_every_grammar', () {
    // ES2015 spells object methods inline in `property_definition`
    // (security review): `function_body` is the boundary that holds.
    for (final v in [EsVersion.es2015, EsVersion.es2025]) {
      for (final src in [
        '{ let f; x = { m(){ var f; } }; }',
        '{ let f; x = { get y(){ var f; } }; }',
      ]) {
        try {
          parseJavascriptTyped(src, v);
        } catch (e) {
          expect('$e'.contains('early error'), isFalse, reason: '$v $src: $e');
        }
      }
    }
  });

  test('class_heritage_is_strict', () {
    expect(
        ok('class C extends (function(){ { function f(){} function f(){} } }) {}'),
        isFalse);
  });

  test('await_cannot_be_binding_name_in_static_block', () {
    expect(ok('class C { static { class await {} } }'), isFalse);
    expect(ok('class C { static { function await() {} } }'), isFalse);
    expect(ok('class C { static { var await; } }'), isFalse);
    expect(ok('class C { static { let await; } }'), isFalse);
  });

  test('the_check_is_linear', () {
    // Many lets and vars in one block: a Vec lookup made this O(L x V).
    const n = 5000;
    final lets = [for (var i = 0; i < n; i++) 'let l$i;'].join();
    final vars = [for (var i = 0; i < n; i++) 'var v$i;'].join();
    final src = '{$lets$vars}';
    parseJavascriptTyped(src, EsVersion.es2025);
    // Deeply nested blocks over a large body: each block used to re-walk
    // its whole subtree.
    final src2 = '${'{let a;' * 40}${'x=1;' * 10000}${'}' * 40}';
    final root = parseJavascript(src2, 'es2025');
    final sw = Stopwatch()..start();
    checkEarlyErrors(root);
    sw.stop();
    expect(sw.elapsedMilliseconds, lessThan(5000), reason: '${sw.elapsed}');
  }, timeout: const Timeout(Duration(minutes: 5)));

  test('yield_early_errors', () {
    // Formal parameters:
    expect(ok('function* g(x = yield) {}'), isFalse);
    expect(ok('function* g(x = yield 1) {}'), isFalse);
    expect(ok('class C { *m(x = yield) {} }'), isFalse);
    expect(ok('class C { m(x = yield) {} }'), isFalse);
    expect(ok('class C { static *m(x = yield) {} }'), isFalse);
    expect(ok('class C { static m(x = yield) {} }'), isFalse);
    expect(ok('"use strict"; function f(x = yield) {}'), isFalse);
    expect(ok('"use strict"; (x = yield) => {}'), isFalse);
    expect(ok('function* g() { (x = yield) => {} }'), isFalse);

    // Static block:
    expect(ok('class C { static { yield; } }'), isFalse);
    expect(ok('class C { static { yield 1; } }'), isFalse);
    expect(ok('"use strict"; class C { static { yield; } }'), isFalse);

    // Strict mode outside generator:
    expect(ok('"use strict"; yield;'), isFalse);
    expect(ok('"use strict"; yield 1;'), isFalse);
    expect(ok('"use strict"; [yield] = [];'), isFalse);
    expect(ok('"use strict"; ({yield} = {});'), isFalse);
    expect(ok('"use strict"; ({a: yield} = {});'), isFalse);
    expect(ok('"use strict"; for (yield in x);'), isFalse);
    expect(ok('"use strict"; for (yield of x);'), isFalse);

    // Target of assignment or update:
    expect(ok('function* g() { (yield) = 1; }'), isFalse);
    expect(ok('function* g() { ((yield)) = 1; }'), isFalse);
    expect(ok('function* g() { (yield) += 1; }'), isFalse);
    expect(ok('function* g() { (yield)++; }'), isFalse);
    expect(ok('function* g() { (yield)--; }'), isFalse);
    expect(ok('function* g() { ++(yield); }'), isFalse);
    expect(ok('function* g() { --(yield); }'), isFalse);
    expect(ok('function* g() { [yield] = []; }'), isFalse);
    expect(ok('function* g() { [(yield)] = []; }'), isFalse);
    expect(ok('function* g() { [ ...yield ] = []; }'), isFalse);
    expect(ok('function* g() { ({a: yield} = {}); }'), isFalse);
    expect(ok('function* g() { ({a: (yield)} = {}); }'), isFalse);
    expect(ok('function* g() { for ((yield) in o); }'), isFalse);
    expect(ok('function* g() { for ((yield) of o); }'), isFalse);

    // Valid generator bodies:
    expect(ok('function* g() { yield; }'), isTrue);
    expect(ok('function* g() { yield 1; }'), isTrue);
    expect(ok('function* g() { yield* [1, 2]; }'), isTrue);
    expect(ok('function* g() { var x = yield; }'), isTrue);
    expect(ok('function* g() { let x = (yield 1); }'), isTrue);
    expect(ok('function* g() { [x = yield] = []; }'), isTrue);
    expect(ok('function* g() { [x = yield 1] = []; }'), isTrue);
    expect(ok('function* g() { obj[yield] = 1; }'), isTrue);
    expect(ok('function* g() { yield\n{ x; } }'), isTrue);
    expect(ok('class C { *m() { yield; } }'), isTrue);
    expect(ok('let o = { *m() { yield; } };'), isTrue);
    expect(ok('function* g() { class C { [yield] = 1; } }'), isTrue);
    expect(ok('function* g() { class C { [yield]() {} } }'), isTrue);
    expect(ok('function* g() { class C { get [yield]() {} } }'), isTrue);
    expect(ok('class C { [yield] = 1; }'), isFalse);
    expect(ok('function* g() { class C { m() { yield; } } }'), isFalse);
  });
}
