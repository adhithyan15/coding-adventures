# frozen_string_literal: true

require "minitest/autorun"
require "coding_adventures_css_lexer"

# Seeded property and fuzz tests: a fixed seed makes every run check the same
# inputs.
class TestCssProperties < Minitest::Test
  L = CodingAdventures::CssLexer
  LexerError = CodingAdventures::Lexer::LexerError

  TOKENS = [
    "a", "é", "md\\:flex", "-webkit-x", "--x", "10px", "50%", "1.5e3", "2E-4px", "1e2%", "#fff", "@media", "rgb(",
    "url(a.png)", "\"s t\"", "'q'", "U+0025-00FF", "<!--", "-->", "::", "~=", "|=", "^=", "$=",
    "*=", "{", "}", "(", ")", "[", "]", ";", ":", ",", ".", "+", ">", "~", "*", "|", "!", "/",
    "=", "&"
  ].freeze
  GAPS = [" ", "  ", "\t", "\n", "\r\n", "\f", " /* c */ ", " /*\n*/ "].freeze
  HOSTILE = ["\\", "\"", "'", "/*", "url(", "\\aaaaaa ", "\0", "$", "`", "?", "\uFEFF", "e+"].freeze

  # Tokens separated by gaps come back exactly, whatever the gaps are.
  def test_property_tokens_round_trip_through_any_gaps
    random = Random.new(23_118)
    300.times do
      chosen = Array.new(random.rand(12)) { TOKENS.sample(random: random) }
      source = chosen.map { |token| GAPS.sample(random: random) + token }.join
      expected = chosen.map { |token| token.start_with?("\"", "'") ? token[1...-1] : token }
      assert_equal expected + [""], L.tokenize(source).map(&:value), source.inspect
    end
  end

  # Any input returns tokens ending in one EOF, or raises LexerError only.
  def test_property_any_bytes_tokenize_or_raise_a_lexer_error
    random = Random.new(9)
    pieces = TOKENS + GAPS + HOSTILE
    600.times do
      source =
        if random.rand(4).zero?
          random.bytes(random.rand(24))
        else
          Array.new(random.rand(14)) { pieces.sample(random: random) }.join
        end
      assert_total(source)
    end
  end

  def test_fuzz_large_inputs_return
    random = Random.new(1_333)
    accepted = 0
    4.times do |round|
      source = +""
      8_000.times { source << TOKENS.sample(random: random) << GAPS.sample(random: random) }
      source.insert(random.rand(source.length), HOSTILE.sample(random: random)) if round.odd?
      accepted += 1 if assert_total(source)
    end
    assert_operator accepted, :>=, 2
    ["a" * 200_000, "\"#{"a" * 200_000}\"", "/*#{"*" * 200_000}*/", "\\31 " * 50_000].each do |source|
      assert assert_total(source)
      refute assert_total("#{source}$")
    end
  end

  # The compiled table says what css.tokens says, also when it is loaded again
  # after its GrammarTools alias is already defined.
  def test_the_compiled_grammar_matches_its_source
    CodingAdventures::GrammarTools.clear_compiled_grammar_cache!
    compiled = CodingAdventures::GrammarTools.load_token_grammar(L::COMPILED_TOKENS_PATH)
    source = CodingAdventures::GrammarTools.parse_token_grammar(File.read(L::CSS_TOKENS_PATH, encoding: "UTF-8"))
    shape = ->(grammar) do
      (grammar.definitions + grammar.skip_definitions).map { |d| [d.name, d.pattern, d.is_regex, d.alias_name] }
    end
    assert_equal shape.call(source), shape.call(compiled)
    assert_equal shape.call(compiled), shape.call(L.token_grammar)
  end

  private

  # True when tokenized, false when refused. Anything else propagates.
  def assert_total(source)
    tokens = L.tokenize(source)
    assert_equal 1, tokens.count { |t| t.type.to_s == "EOF" }
    assert_equal "EOF", tokens.last.type.to_s
    true
  rescue LexerError
    false
  end
end
