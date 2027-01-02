# frozen_string_literal: true

require "minitest/autorun"
require "coding_adventures_css_lexer"

# A stylesheet is network input, so tokenize validates what it is given and
# bounds its size (code/specs/16-css-parser.md, "Resource limits"). Every
# refusal is a typed error and nothing is truncated.
class TestCssInputValidation < Minitest::Test
  L = CodingAdventures::CssLexer
  LexerError = CodingAdventures::Lexer::LexerError

  def values(source) = L.tokenize(source).map(&:value)

  def test_the_limits_are_the_documented_numbers
    assert_equal 2 * 1024 * 1024, L::MAX_SOURCE_BYTES
    assert_equal 256 * 1024, L::MAX_TOKENS
  end

  def test_cwe_20_something_that_is_not_a_string_is_a_type_error
    [nil, 5, :a, ["a"]].each do |input|
      error = assert_raises(TypeError) { L.tokenize(input) }
      assert_includes error.message, "String"
    end
  end

  def test_bytes_that_are_not_utf8_are_a_lexer_error
    ["a\xff", "\xc3", "p{}\x80"].each do |input|
      assert_raises(LexerError) { L.tokenize(input) }
      assert_raises(LexerError) { L.tokenize(input.b) }
    end
    error = assert_raises(LexerError) { L.tokenize("a{}\n\xff") }
    assert_equal [1, 1], [error.line, error.column]
  end

  def test_other_encodings_are_converted
    assert_equal ["é", ""], values("é".b)
    assert_equal ["é", ""], values("é".encode(Encoding::UTF_16LE))
    assert_equal ["a", ""], values("a".encode(Encoding::US_ASCII))
    # A lone surrogate cannot be converted.
    assert_raises(LexerError) { L.tokenize("\x00\xd8".dup.force_encoding(Encoding::UTF_16LE)) }
  end

  def test_one_byte_order_mark_is_removed
    assert_equal values("a{}"), values("\uFEFFa{}")
    assert_equal ["\uFEFFa", ""], values("\uFEFF\uFEFFa")
  end

  def test_cwe_400_the_byte_limit_is_exact
    [L::MAX_SOURCE_BYTES - 1, L::MAX_SOURCE_BYTES].each do |length|
      assert_equal [""], values(" " * length)
    end
    error = assert_raises(LexerError) { L.tokenize(" " * (L::MAX_SOURCE_BYTES + 1)) }
    assert_includes error.message, "larger than the supported limit"
  end

  # Bytes are what is counted, not characters. The limits are parameters, so
  # their edges are tested at a size the lexer handles quickly.
  def test_the_byte_limit_counts_bytes
    assert_equal ["é", ""], L.tokenize("é", max_bytes: 2).map(&:value)
    assert_raises(LexerError) { L.tokenize("é", max_bytes: 1) }
  end

  def test_cwe_400_the_token_limit_is_exact
    [99, 100].each do |count|
      assert_equal count + 1, L.tokenize(";" * count, max_tokens: 100).length
    end
    error = assert_raises(LexerError) { L.tokenize(";" * 101, max_tokens: 100) }
    assert_includes error.message, "more tokens than the supported limit"
  end
end
