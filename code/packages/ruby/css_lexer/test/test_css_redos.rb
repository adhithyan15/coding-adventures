# frozen_string_literal: true

require "minitest/autorun"
require "timeout"
require "coding_adventures_css_lexer"

# CWE-1333. A stylesheet is network input, so no token pattern may backtrack
# exponentially. It once did: a hex escape could end after any of its digits,
# the rest being read as name characters, and a failing FUNCTION match tried
# every combination (16 s for ten escapes).
class TestCssRedos < Minitest::Test
  # The patterns that contain the escape alternative.
  ESCAPED = %w[SCIENTIFIC_DIMENSION DIMENSION HASH AT_KEYWORD FUNCTION CUSTOM_PROPERTY IDENT].freeze

  # Independent of timing: Ruby reports whether it can match in linear time.
  # Bounded repetition such as {1,6} defeats that, so the grammar spells the
  # six digits out.
  def test_cwe_1333_escape_patterns_are_linear_time
    skip "Regexp.linear_time? needs Ruby 3.2" unless Regexp.respond_to?(:linear_time?)
    patterns = CodingAdventures::CssLexer.token_grammar.definitions.select { |d| ESCAPED.include?(d.name) }
    assert_equal ESCAPED.size, patterns.size
    patterns.each do |definition|
      assert Regexp.linear_time?(Regexp.new(definition.pattern)), definition.name
    end
  end

  # A wall-clock bound, deliberately generous: this takes well under a second,
  # and the ambiguous pattern would not finish in the age of the universe.
  def test_cwe_1333_many_escapes_before_a_failure_still_finish
    ["", "@", "#", "--", "1"].each do |prefix|
      ["\\aaaaaa", "\\aaaaaa ", "\\111111"].each do |unit|
        source = prefix + unit * 10_000 + "$("
        Timeout.timeout(60) do
          assert_raises(StandardError) { CodingAdventures::CssLexer.tokenize(source) }
        end
      end
    end
  end

  # The number patterns too: a digit run must split only one way.
  def test_cwe_1333_number_patterns_are_linear_time
    skip "Regexp.linear_time? needs Ruby 3.2" unless Regexp.respond_to?(:linear_time?)
    numbers = CodingAdventures::CssLexer.token_grammar.definitions
      .select { |d| d.name.end_with?("DIMENSION", "PERCENTAGE", "NUMBER") }
    assert_equal 6, numbers.size
    numbers.each do |definition|
      assert Regexp.linear_time?(Regexp.new(definition.pattern)), definition.name
    end
  end

  # Issue #23336: an exponent belongs to its number.
  def test_exponent_numbers_are_one_token
    ["1e3", "1E-5", "-2.5e+3", ".5e3", "1e3px", "1e300%", "1e", "1ex"].each do |source|
      assert_equal [source, ""], CodingAdventures::CssLexer.tokenize(source).map(&:value)
    end
    assert_equal ["1e", "+", ""], CodingAdventures::CssLexer.tokenize("1e+").map(&:value)
  end

  def test_hex_escapes_keep_their_meaning
    ["\\31x", "\\0000311", "\\31 x", "1\\31x", "1\\a1", "1\\31 x"].each do |source|
      tokens = CodingAdventures::CssLexer.tokenize(source)
      assert_equal [source, ""], tokens.map(&:value), source.inspect
    end
  end
end
