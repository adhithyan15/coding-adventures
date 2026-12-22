# frozen_string_literal: true

require_relative "test_helper"

# ================================================================
# ts5.8 grammar gaps (#21879)
# ================================================================
#
# The grammar-driven parser is an ordered-choice packrat PEG: an
# alternation commits to the FIRST alternative that matches and never
# comes back when a later token fails. Contextual words such as
# `keyof`, `readonly`, `infer`, `type` and `as` lex as NAME, so a rule
# that accepts a bare NAME matches a prefix of the form that starts
# with the word. ts5.8.grammar had six gaps of that kind or of plain
# omission; the compiled _grammar_ts5_8.rb is regenerated from the
# fixed grammar:
#
#   | rule                 | source that did not parse            |
#   |----------------------|--------------------------------------|
#   | primary_type         | `keyof T`, `readonly T[]`, `infer U` |
#   | conditional_type     | `T extends U ? X : Y`                |
#   | import/export_spec.  | `{ type X }`, `{ type X as Y }`      |
#   | typed_parameter_list | `f(a, b,)`                           |
#   | call_expression      | `super(1)`                           |
#   | ts_as_expression     | `x as const`, `x as unknown as T`    |
#
# The second half checks the forms the new ordering must keep:
# `{ type }` and `{ type as t }` still import a binding NAMED `type`,
# a rest parameter still follows a comma, and generic array types and
# unions still parse.
# ================================================================

class TestTypescriptTs58GrammarGaps < Minitest::Test
  ASTNode = CodingAdventures::Parser::ASTNode

  def parse(source)
    CodingAdventures::TypescriptParser.parse(source, version: "ts5.8")
  end

  # Depth-first list of every node whose rule_name is `name`.
  def find_all(node, name)
    return [] unless node.is_a?(ASTNode)

    own = (node.rule_name == name) ? [node] : []
    own + node.children.flat_map { |child| find_all(child, name) }
  end

  # The values of a node's direct token children, in order.
  def token_values(node)
    node.children.reject { |child| child.is_a?(ASTNode) }.map(&:value)
  end

  # ------------------------------------------------------------------
  # New forms
  # ------------------------------------------------------------------

  def test_keyof_type_operator
    primaries = find_all(parse("let k: keyof T;"), "primary_type")
    assert(primaries.any? { |p| token_values(p).first == "keyof" })
  end

  def test_readonly_array_type
    primaries = find_all(parse("let m: readonly number[];"), "primary_type")
    assert(primaries.any? { |p| token_values(p).first == "readonly" })
  end

  def test_conditional_type_with_infer
    ast = parse("type A<T> = T extends Array<infer U> ? U : never;")
    conditional = find_all(ast, "conditional_type").find { |c| token_values(c).include?("?") }
    refute_nil conditional, "the extends form of conditional_type should be built"
    assert_equal %w[extends ? :], token_values(conditional)
    assert(find_all(ast, "primary_type").any? { |p| token_values(p) == %w[infer U] })
  end

  def test_type_only_import_specifiers
    specs = find_all(parse('import { type X, y } from "z";'), "import_specifier")
    assert_equal [%w[type X], %w[y]], specs.map { |s| token_values(s) }

    specs = find_all(parse('import { type X as Y } from "z";'), "import_specifier")
    assert_equal [%w[type X as Y]], specs.map { |s| token_values(s) }
  end

  def test_type_only_export_specifier
    specs = find_all(parse("export { type X, y };"), "export_specifier")
    assert_equal [%w[type X], %w[y]], specs.map { |s| token_values(s) }
  end

  def test_trailing_comma_in_typed_parameters
    list = find_all(parse("function f(a: number, b: string,) {}"), "typed_parameter_list").first
    assert_equal 2, find_all(list, "typed_parameter").length
    assert_equal ",", list.children.last.value
  end

  def test_super_call
    ast = parse("class A extends B { constructor() { super(1); } }")
    calls = find_all(ast, "call_expression")
    assert(calls.any? { |c| token_values(c).first == "super" })
  end

  def test_as_const
    as_expr = find_all(parse("const a = [1, 2] as const;"), "ts_as_expression").first
    refute_nil as_expr
    assert_equal %w[as const], token_values(as_expr)
  end

  def test_as_chain
    as_expr = find_all(parse("const a = b as unknown as C;"), "ts_as_expression").first
    refute_nil as_expr
    assert_equal %w[as as], token_values(as_expr)
    assert_equal 2, as_expr.children.count { |c| c.is_a?(ASTNode) && c.rule_name == "type_expression" }
  end

  # ------------------------------------------------------------------
  # Forms the new ordering must keep
  # ------------------------------------------------------------------

  def test_binding_named_type_still_imports
    specs = find_all(parse('import { type } from "z";'), "import_specifier")
    assert_equal [%w[type]], specs.map { |s| token_values(s) }
  end

  def test_binding_named_type_with_alias_still_imports
    specs = find_all(parse('import { type as t } from "z";'), "import_specifier")
    assert_equal [%w[type as t]], specs.map { |s| token_values(s) }
  end

  def test_rest_parameter_after_comma
    ast = parse("function f(a, ...r) {}")
    assert_equal 1, find_all(ast, "rest_typed_parameter").length
  end

  def test_generic_array_type
    ast = parse("let z: Foo<Bar>[];")
    refs = find_all(ast, "type_reference")
    assert_equal %w[Foo Bar], refs.map { |r| token_values(r).first }
    assert_equal 1, find_all(ast, "type_arguments").length
  end

  def test_union_type
    unions = find_all(parse("let u: A | B | C;"), "union_type")
    assert(unions.any? { |u| token_values(u) == %w[| |] })
  end
end
