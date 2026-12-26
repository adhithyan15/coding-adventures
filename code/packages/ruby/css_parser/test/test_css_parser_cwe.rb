# frozen_string_literal: true

# One attack per weakness class declared in
# code/specs/css_parser-ruby.hardening.json.

require "minitest/autorun"
require "timeout"
require "coding_adventures_css_parser"

class TestCssParserCwe < Minitest::Test
  TYPED = [CodingAdventures::Lexer::LexerError, CodingAdventures::Parser::GrammarParseError].freeze
  SHEET = "@media screen { a.b > #c[d=\"e\"] { f: 1px url(g) !important; h:i{j:k} } }"

  def outcome(source)
    CodingAdventures::CssParser.parse(source)
    :parsed
  rescue *TYPED
    :refused
  end

  # Nesting once ran the recursive parser out of stack: an uncaught
  # SystemStackError instead of a parse error.
  def test_cwe_248_nothing_but_typed_errors_leave_the_parser
    (0..SHEET.length).each { |length| assert_includes %i[parsed refused], outcome(SHEET[0, length]) }
    ["p{" * 2_000, "p{a:" + "f(" * 2_000, "a{" * 1_000 + "}" * 1_000, "}}", "$", "\xff".b].each do |source|
      Timeout.timeout(60) { assert_equal :refused, outcome(source), source[0, 20] }
    end
  end

  def test_cwe_674_the_nesting_limit_is_exact
    limit = CodingAdventures::CssParser::MAX_NESTING
    [limit - 1, limit].each do |depth|
      assert_equal :parsed, outcome("a{" * depth + "}" * depth), depth.to_s
    end
    assert_equal :refused, outcome("a{" * (limit + 1) + "}" * (limit + 1))
    # Braces inside a string nest nothing.
    assert_equal :parsed, outcome("a{b:\"#{"{(" * 200}\"}")
  end

  def test_cwe_400_a_source_over_the_byte_limit_is_refused
    limit = CodingAdventures::CssLexer::MAX_SOURCE_BYTES
    assert_equal :parsed, outcome(" " * limit)
    assert_equal :refused, outcome(" " * (limit + 1))
  end

  def test_cwe_20_something_that_is_not_a_string_is_a_type_error
    [nil, 1, [], :a].each do |source|
      assert_raises(TypeError) { CodingAdventures::CssParser.parse(source) }
    end
  end

  def test_cwe_1333_many_escapes_before_a_failure_still_finish
    ["", "@", "#"].each do |prefix|
      source = prefix + "\\aaaaaa " * 10_000 + "$("
      Timeout.timeout(60) { assert_equal :refused, outcome(source) }
    end
  end
end
