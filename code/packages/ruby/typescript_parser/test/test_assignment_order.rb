# frozen_string_literal: true

require_relative "test_helper"

# ================================================================
# assignment_expression ordering (#22207)
# ================================================================
#
# The grammar-driven parser is an ordered-choice packrat PEG. An
# alternation commits to the FIRST alternative that matches and never
# revisits that choice when a later token fails. So in
#
#   assignment_expression = conditional_expression
#                         | left_hand_side_expression assignment_operator ...
#
# the conditional matches the `x` of `x = 5;`, the alternation is done,
# and the statement then fails at `=`. ts1.0, ts2.0, ts3.0, ts5.0 and
# ts5.8 were written that way, so no assignment parsed under them. The
# conditional also matches a prefix of `(a) => a` and `x as T`, so those
# forms were dead in ts3.0-ts5.8 too.
#
# The grammars now list the assignment form first and the conditional
# last. These tests drive every versioned compiled grammar
# (_grammar_tsX_Y.rb) through the version-selecting `parse` entry point:
#
#   | form          | versions          |
#   |---------------|-------------------|
#   | `x = 5;` etc. | all six           |
#   | `x ??= y;`    | ts5.0, ts5.8      |
#   | arrows        | ts2.0 and later   |
#   | async arrows  | ts3.0 and later   |
#   | `yield`       | ts2.0 and later   |
#   | `as`/`satisfies` | ts3.0 and later |
#
# The negative control rebuilds each grammar with the conditional moved
# back to the front and checks that `x = 5;` fails again, so these tests
# would catch the ordering being undone.
# ================================================================

class TestTypescriptAssignmentOrder < Minitest::Test
  ASTNode = CodingAdventures::Parser::ASTNode
  GT = CodingAdventures::GrammarTools

  VERSIONS = %w[ts1.0 ts2.0 ts3.0 ts4.0 ts5.0 ts5.8].freeze
  ASSIGNMENTS = ["x = 5;", "a.b = c;", "a[i] += 1;", "x = y = z;"].freeze

  def parse(source, version)
    CodingAdventures::TypescriptParser.parse(source, version: version)
  end

  # Depth-first list of every rule name in the tree.
  def rule_names(node)
    return [] unless node.is_a?(ASTNode)

    [node.rule_name] + node.children.flat_map { |child| rule_names(child) }
  end

  # The first assignment_expression whose first child is the
  # left_hand_side_expression, i.e. the node the assignment form built.
  def assignment_node(node)
    return nil unless node.is_a?(ASTNode)
    if node.rule_name == "assignment_expression" &&
        node.children.first.is_a?(ASTNode) &&
        node.children.first.rule_name == "left_hand_side_expression"
      return node
    end

    node.children.each do |child|
      found = assignment_node(child)
      return found if found
    end
    nil
  end

  def assert_assignment(source, version)
    ast = parse(source, version)
    node = assignment_node(ast)
    refute_nil node, "#{version}: #{source.inspect} should parse as an assignment"
    assert_equal "assignment_operator", node.children[1].rule_name
  end

  # ------------------------------------------------------------------
  # Assignments parse under every version
  # ------------------------------------------------------------------

  def test_assignments_parse_under_every_version
    VERSIONS.each do |version|
      ASSIGNMENTS.each { |source| assert_assignment(source, version) }
    end
  end

  def test_logical_assignment_parses_where_supported
    %w[ts5.0 ts5.8].each { |version| assert_assignment("x ??= y;", version) }
  end

  def test_chained_assignment_nests_to_the_right
    VERSIONS.each do |version|
      outer = assignment_node(parse("x = y = z;", version))
      inner = assignment_node(outer.children[2])
      refute_nil inner, "#{version}: `y = z` should be the right operand"
    end
  end

  # ------------------------------------------------------------------
  # The other alternatives still parse
  # ------------------------------------------------------------------

  def test_conditional_still_parses_under_every_version
    VERSIONS.each do |version|
      names = rule_names(parse("a ? b : c;", version))
      assert_includes names, "conditional_expression", version
      assert_nil assignment_node(parse("a ? b : c;", version)), version
    end
  end

  def test_arrow_functions_parse
    (VERSIONS - %w[ts1.0]).each do |version|
      ["(a) => a;", "a => a;", "x = (a) => a;"].each do |source|
        assert_includes rule_names(parse(source, version)), "arrow_function",
          "#{version}: #{source.inspect}"
      end
    end
  end

  def test_async_arrow_and_yield_parse
    %w[ts3.0 ts4.0 ts5.0 ts5.8].each do |version|
      assert_includes rule_names(parse("async (a) => a;", version)), "async_arrow_function", version
      assert_includes rule_names(parse("function* g() { yield x; }", version)), "yield_expression", version
    end
    assert_equal "program", parse("function* g() { yield x; }", "ts2.0").rule_name
  end

  def test_as_and_satisfies_parse
    %w[ts3.0 ts4.0 ts5.0 ts5.8].each do |version|
      assert_includes rule_names(parse("x as T;", version)), "ts_as_expression", version
      assert_includes rule_names(parse("x satisfies T;", version)), "ts_satisfies_expression", version
      assert_includes rule_names(parse("x = y as T;", version)), "ts_as_expression", version
    end
  end

  # ------------------------------------------------------------------
  # Negative control: the old order (conditional first) fails `x = 5;`
  # ------------------------------------------------------------------

  # Rebuild a compiled grammar with conditional_expression moved back to
  # the front of assignment_expression, as ts5.8 had it before #22207.
  def conditional_first(grammar)
    rules = grammar.rules.map do |rule|
      next rule unless rule.name == "assignment_expression"

      choices = rule.body.choices
      conditional = choices.find { |c| c.is_a?(GT::RuleReference) && c.name == "conditional_expression" }
      refute_nil conditional
      rule.with(body: GT::Alternation.new(choices: [conditional] + (choices - [conditional])))
    end
    GT::ParserGrammar.new(rules: rules, version: grammar.version)
  end

  def parse_with(grammar, source, version)
    tokens = CodingAdventures::TypescriptLexer.tokenize(source, version: version)
    CodingAdventures::Parser::GrammarDrivenParser.new(tokens, grammar).parse
  end

  def test_negative_control_conditional_first_fails_assignment
    VERSIONS.each do |version|
      legacy = conditional_first(CodingAdventures::TypescriptParser.parser_grammar(version))
      assert_raises(CodingAdventures::Parser::GrammarParseError, version) do
        parse_with(legacy, "x = 5;", version)
      end
      # The rebuilt grammar is otherwise intact: a conditional parses.
      assert_equal "program", parse_with(legacy, "a ? b : c;", version).rule_name
    end
  end
end
