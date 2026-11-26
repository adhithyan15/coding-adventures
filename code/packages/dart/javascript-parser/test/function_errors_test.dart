/// Mirror of the reference crate's `function_errors.rs` test
/// module.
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
  test('duplicate_parameters', () {
    expect(ok("function f(a, a) { 'use strict'; }"), isFalse);
    expect(ok("'use strict'; function f(a, a) {}"), isFalse);
    expect(ok('function f(a, a = 1) {}'), isFalse);
    expect(ok('function f(a, [a]) {}'), isFalse);
    expect(ok('(a, a) => 1'), isFalse);
    expect(ok('async (a, a) => 1'), isFalse);
    expect(ok('({ m(a, a) {} })'), isFalse);
    expect(ok('({ async m(a, a) {} })'), isFalse);
    expect(ok('(async function (x = 0, x) {})'), isFalse);
    expect(ok('(async function* (x = 0, x) {})'), isFalse);
    expect(ok('class C { m(a, a) {} }'), isFalse);
    // Sloppy functions with simple parameters may repeat a name.
    expect(ok('function f(a, a) {}'), isTrue);
    expect(ok('(function (a, a) {})'), isTrue);
    expect(ok('(async function (a, a) {})'), isTrue);
    expect(ok('function f(a, b) { var a; }'), isTrue);
  });

  test('use_strict_needs_simple_parameters', () {
    expect(ok("function f(a = 1) { 'use strict'; }"), isFalse);
    expect(ok("function f([a]) { 'use strict'; }"), isFalse);
    expect(ok("function f(...a) { 'use strict'; }"), isFalse);
    expect(ok("(async function ({ a }) { 'use strict'; })"), isFalse);
    expect(ok("({ m(a = 0) { 'use strict'; } })"), isFalse);
    expect(ok("({ set m(a = 0) { 'use strict'; } })"), isFalse);
    expect(ok("(a = 1) => { 'use strict'; }"), isFalse);
    expect(ok("function f(a) { 'use strict'; }"), isTrue);
    expect(ok("function f(a = 1) { 'use sloppy'; }"), isTrue);
    expect(ok("function f(a = 1) { f(); 'use strict'; }"), isTrue);
  });

  test('rest_parameter_is_last_without_a_comma', () {
    expect(ok('function f(...a,) {}'), isFalse);
    expect(ok('(async function (...a,) {})'), isFalse);
    expect(ok('({ m(...a,) {} })'), isFalse);
    expect(ok('function f(...a, b) {}'), isFalse);
    expect(ok('function f(a, ...b) {}'), isTrue);
    expect(ok('function f(a,) {}'), isTrue);
  });

  test('rest_element_is_last_in_array_binding_pattern', () {
    expect(ok('function f([...a, b]) {}'), isFalse);
    expect(ok('function f([...a,]) {}'), isFalse);
    expect(ok('({ m([...a, b]) {} })'), isFalse);
    expect(ok('for (let [...a, b] of c) ;'), isFalse);
    expect(ok('var [...a, b] = c;'), isFalse);
    expect(ok('function f([a, ...b]) {}'), isTrue);
  });

  test('strict_binding_names', () {
    expect(ok("'use strict'; function eval() {}"), isFalse);
    expect(ok("function f(eval) { 'use strict'; }"), isFalse);
    expect(ok("function arguments() { 'use strict'; }"), isFalse);
    expect(ok("'use strict'; (async function arguments() {})"), isFalse);
    expect(ok("({ set x(eval) { 'use strict'; } })"), isFalse);
    expect(ok("'use strict'; ({ set x(arguments) {} })"), isFalse);
    expect(ok("'use strict'; var eval;"), isFalse);
    expect(ok("'use strict'; try {} catch (eval) {}"), isFalse);
    expect(ok("'use strict'; var public;"), isFalse);
    expect(ok("'use strict'; public = 1;"), isFalse);
    expect(ok("({ get x() { 'use strict'; public = 42; } })"), isFalse);
    expect(ok('function eval() {}'), isTrue);
    expect(ok('var public = 1; ({ public: 1 }).public;'), isTrue);
  });

  test('let_is_reserved_in_strict_code', () {
    expect(ok("'use strict'; if (0) let\nx = 1;"), isFalse);
    expect(ok("'use strict'; if (0) let\n{}"), isFalse);
    expect(ok('class C { m() { if (0) let\nx = 1; } }'), isFalse);
    expect(ok("function f() { 'use strict'; L: let\n{} }"), isFalse);
    expect(ok('if (0) let\nx = 1;'), isTrue);
    expect(ok("function f() { 'use strict'; if (0) { let y = 1; } }"), isTrue);
  });

  test('strict_literals_and_with', () {
    expect(ok("'use strict'; with (a) {}"), isFalse);
    expect(ok("({ m() { 'use strict'; with (a) {} } })"), isFalse);
    expect(ok('class C { m() { with (a) {} } }'), isFalse);
    expect(ok("'use strict'; '\\07';"), isFalse);
    expect(ok("'use strict'; `${'\\07'}`;"), isFalse);
    expect(ok("'use strict'; 010;"), isFalse);
    expect(ok('with (a) {}'), isTrue);
    expect(ok("'\\07'; 010;"), isTrue);
    expect(ok("'use strict'; '\\0'; 0.5; 0;"), isTrue);
  });

  test('parameters_clash_with_body_lexical_names', () {
    expect(ok('function f(a) { let a; }'), isFalse);
    expect(ok('(async function (a) { const a = 0; })'), isFalse);
    expect(ok('({ m(a) { class a {} } })'), isFalse);
    expect(ok('(a) => { let a; }'), isFalse);
    expect(ok('function f(a) { var a; }'), isTrue);
    expect(ok('function f(a) { function a() {} }'), isTrue);
    expect(ok('function f(a) { { let a; } }'), isTrue);
  });

  test('await_is_reserved_in_async_functions', () {
    expect(ok('(async function () { var await; })'), isFalse);
    expect(ok('(async function () { void await; })'), isFalse);
    expect(ok('(async function () { await: ; })'), isFalse);
    expect(ok('({ async m() { void await; } })'), isFalse);
    expect(ok('(async function* () { var await; })'), isFalse);
    expect(ok('(async function (await) {})'), isFalse);
    expect(ok('(async function* await() {})'), isFalse);
    expect(ok('({ async m(await) {} })'), isFalse);
    expect(ok('var await; function f() { var await; }'), isTrue);
    // `await(x)` is an await expression, not a call of an identifier.
    expect(ok('(async function () { return await(x); })'), isTrue);
    expect(ok('(async function () { ({ await: 1 }).await; })'), isTrue);
    expect(ok('(async function () { (() => { var await; }); })'), isTrue);
  });

  test('async_takes_no_line_terminator', () {
    expect(ok('({ async\n m() {} })'), isFalse);
    expect(ok('({ async m() {} })'), isTrue);
    expect(ok('({ async: 1, async\n })'), isTrue);
    // Elsewhere the break is legal: `async` is an identifier, then ASI.
    expect(ok('async\nfunction foo() {}'), isTrue);
    expect(ok('async\nx => {}'), isTrue);
    expect(ok('class C { async\n m() {} }'), isTrue);
  });

  test('super_property_needs_a_method', () {
    expect(ok('(async function () { super.x; })'), isFalse);
    expect(ok('(function () { super.x; })'), isFalse);
    expect(ok('function f() { super.x; }'), isFalse);
    expect(ok('(async function (a = super.x) {})'), isFalse);
    expect(ok('function f() { (() => super.x); }'), isFalse);
    expect(ok('({ m() { super.x; } })'), isTrue);
    expect(ok('({ m() { (() => super.x); } })'), isTrue);
    expect(ok('({ get m() { return super.x; } })'), isTrue);
    expect(ok('class C { m() { super.x; } }'), isTrue);
    expect(ok('class C { static x = super.y; }'), isTrue);
    expect(ok('class C { static { super.y; } }'), isTrue);
  });

  test('template_escapes', () {
    expect(ok(r'`\u{10FFFFF}`'), isFalse);
    expect(ok(r'`\u{10FFFFF}${1}right`'), isFalse);
    expect(ok(r'`\07`'), isFalse);
    expect(ok(r'`\1`'), isFalse);
    expect(ok(r'`\xg0`'), isFalse);
    expect(ok(r'`\u00g0`'), isFalse);
    expect(ok(r'`a${1}\u{}`'), isFalse);
    expect(ok(r'`\u{10FFFF}\x41\u0041\0\n\``'), isTrue);
    expect(ok(r'tag`\07 \u{10FFFFF} \xg`'), isTrue);
    expect(ok(r'a.b`\1`'), isTrue);
  });

  test('optional_chain_takes_no_template', () {
    expect(ok('a?.b`x`'), isFalse);
    expect(ok('a?.b\n`x`'), isFalse);
    expect(ok('a?.b.c`x`'), isFalse);
    expect(ok('(a?.b)`x`'), isTrue);
    expect(ok('a?.b + `x`'), isTrue);
    expect(ok('a.b`x`'), isTrue);
  });

  test('for_of_heads_take_no_initializer', () {
    expect(ok('for (let x = 1 of y) ;'), isFalse);
    expect(ok('for (var x = 1 of y) ;'), isFalse);
    expect(ok('for (const x = 1 in y) ;'), isFalse);
    expect(ok('for (let x of y) ;'), isTrue);
  });

  test('assignment_targets', () {
    expect(ok('(async function () {}) = 1'), isFalse);
    expect(ok('(async function* () {}) = 1'), isFalse);
    expect(ok('(async function foo() { } = 1)'), isFalse);
    expect(ok('({ m() {} } = 1)'), isFalse);
    expect(ok('[{ get x() {} }] = [{}]'), isFalse);
    expect(ok('[...{ get x() {} }] = [[]]'), isFalse);
    expect(ok('({ x: { get x() {} } } = {})'), isFalse);
    expect(ok('[{ set y(v) {} }?.y = 42] = [23]'), isFalse);
    expect(ok('({ x: { set y(v) {} }?.y = 42 } = {})'), isFalse);
    expect(ok('for ({ m() {} } in {}) ;'), isFalse);
    expect(ok('for ([{ get x() {} }] of []) ;'), isFalse);
    expect(ok('a?.b = 1'), isFalse);
    expect(ok('[...a, b] = c'), isFalse);
    expect(ok('[...a,] = c'), isFalse);
    expect(ok('({...a, b} = c)'), isFalse);
    expect(ok('({...[a]} = c)'), isFalse);
    expect(ok('[a] += 1'), isFalse);
    expect(ok('1 = 2'), isFalse);
    expect(ok('[a, b = 1, ...c] = d'), isTrue);
    expect(ok('({ a, b: c, d: [e], ...f } = g)'), isTrue);
    expect(ok('[...[a, b]] = c'), isTrue);
    expect(ok('[a.b, c[d], ...e.f] = g'), isTrue);
    expect(ok('({ x: a.b = 1 } = c)'), isTrue);
    expect(ok('for ([a, b] of c) ;'), isTrue);
    expect(ok('a.b = 1; a[b] += 1; a = b = c'), isTrue);
  });
}
