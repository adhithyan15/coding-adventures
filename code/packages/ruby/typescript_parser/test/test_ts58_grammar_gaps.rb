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
#
# Slice B1 added five more forms:
#
#   | rule                     | source that did not parse                |
#   |--------------------------|------------------------------------------|
#   | call / member_expression | `f<T>(x)`, `new Set<string>()`           |
#   | type_member              | `{ a: string; b: number }`, `{ a, b }`   |
#   | union / intersection     | `type X = \| A \| B`                     |
#   | property_name, member    | `{ default: 1 }`, `x.new`, `{ new: T }`  |
#   | array_type               | `(typeof X)[number]`, `T["k"]`, `T[K][]` |
#
# `a < b > (c)` is read as tsc reads it, a call with type argument `b`;
# `a < b > c` and `a < b && c > (d)` stay comparisons.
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

  # The rule names of a node's direct child nodes, in order.
  def child_rules(node)
    node.children.select { |child| child.is_a?(ASTNode) }.map(&:rule_name)
  end

  # token_values of every `name` node, each joined by spaces.
  def all_tokens(ast, name)
    find_all(ast, name).map { |node| token_values(node).join(" ") }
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
  # New forms, slice B1
  # ------------------------------------------------------------------

  def test_type_arguments_on_new
    news = find_all(parse("new Set<string>();"), "member_expression")
      .select { |node| token_values(node).first == "new" }
    assert(news.any? { |node| child_rules(node).include?("type_arguments") })

    ast = parse("new Map<number, number>();")
    assert_equal 1, find_all(ast, "type_arguments").length
    assert_equal [","], all_tokens(ast, "type_argument_list")
  end

  def test_type_arguments_on_call
    calls = find_all(parse("f<T>(x);"), "call_expression")
    assert_equal 1, calls.length
    assert_equal %w[type_arguments arguments], child_rules(calls.first).last(2)
  end

  def test_ambiguous_call_reads_as_tsc_does
    ast = parse("a < b > (c);")
    calls = find_all(ast, "call_expression")
    assert_equal 1, calls.length
    assert_includes child_rules(calls.first), "type_arguments"
    refute_includes all_tokens(ast, "relational_expression"), "< >"
  end

  def test_type_member_separators
    assert_equal [";", ""], all_tokens(parse("let t: { a: string; b: number };"), "type_member")
    assert_equal [",", ""], all_tokens(parse("let u: { a: string, b: number };"), "type_member")
  end

  def test_leading_union_and_intersection_operator
    assert_includes all_tokens(parse("type X = | A | B;"), "union_type"), "| |"
    assert_includes all_tokens(parse("type Y = & A & B;"), "intersection_type"), "& &"
  end

  def test_reserved_word_property_names
    assert_equal %w[default new], all_tokens(parse("let o = { default: false, new: 1 };"), "reserved_word")
    assert_equal %w[default new], all_tokens(parse("x.default; y.new;"), "reserved_word")
    assert_equal %w[default delete],
      all_tokens(parse("interface I { default: string; delete(): void }"), "reserved_word")

    ast = parse("let t: { new: number };")
    assert_equal %w[new], all_tokens(ast, "reserved_word")
    assert_empty find_all(ast, "construct_signature")
  end

  def test_indexed_access_types
    indexed = find_all(parse("type A = (typeof X)[number];"), "array_type")
      .select { |node| child_rules(node).include?("type_expression") }
    assert_equal 1, indexed.length
    assert_equal %w[[ ]], token_values(indexed.first)
    assert_equal 1, find_all(parse('type B = T["k"];'), "literal_type").length
    assert_includes all_tokens(parse("type C = T[K][];"), "array_type"), "[ ] [ ]"
  end

  def test_mapped_type_member_separator
    ast = parse("type M = { [K in T]: X; };")
    mapped = find_all(ast, "mapped_type")
    assert_equal 1, mapped.length
    assert_equal %w[; }], token_values(mapped.first).last(2)
    assert_empty find_all(ast, "object_type")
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

  def test_comparisons_that_are_not_calls
    ast = parse("a < b > c;")
    assert_empty find_all(ast, "type_arguments")
    assert_empty find_all(ast, "call_expression")
    assert_includes all_tokens(ast, "relational_expression"), "< >"
    assert_empty find_all(parse("a < b && c > (d);"), "type_arguments")
  end

  def test_nested_generic_calls
    assert_equal 2, find_all(parse("f<Array<number> >(x);"), "type_arguments").length
    ast = parse("f<Map<string, Set<Array<T> > > >(x);")
    assert_equal 4, find_all(ast, "type_arguments").length
    assert_equal 1, find_all(ast, "call_expression").length
  end

  # Flat lists of comparisons parse at any practical length. Each `a < b`
  # could start a type argument list, and without the grammar's fast-fail
  # check each later one nested inside the one before, so the rule depth
  # grew with the length of the list. n items must give n comparisons and
  # no type arguments; a chain of n names joined by `<` must give one
  # comparison with n - 1 operators.
  def test_flat_comparison_lists
    [50, 200].each do |n|
      pairs = Array.new(n, "a < b").join(", ")
      items = Array.new(n) { |k| "i < #{k}" }.join(", ")
      ["f(#{pairs});", "x = [#{items}];"].each do |source|
        ast = parse(source)
        assert_empty find_all(ast, "type_arguments")
        assert_equal n, all_tokens(ast, "relational_expression").count("<")
      end
      ast = parse("x = #{Array.new(n, "a").join(" < ")};")
      assert_empty find_all(ast, "type_arguments")
      assert_includes all_tokens(ast, "relational_expression"), Array.new(n - 1, "<").join(" ")
    end
  end

  def test_mapped_type_without_separator
    ast = parse("type M = { [K in T]: X };")
    assert_equal 1, find_all(ast, "mapped_type").length
    assert_empty find_all(ast, "object_type")
  end

  def test_quoted_property_name_stays_a_string
    ast = parse('x = { "default": 1 };')
    assert_empty find_all(ast, "reserved_word")
    names = find_all(ast, "property_name")
    assert_equal 1, names.length
    assert_equal "STRING", names.first.children.first.type.to_s
  end

  def test_still_rejects
    ["let t: { a: string b: number };", 'x."new";'].each do |source|
      assert_raises(CodingAdventures::Parser::GrammarParseError, source) { parse(source) }
    end
  end
end
