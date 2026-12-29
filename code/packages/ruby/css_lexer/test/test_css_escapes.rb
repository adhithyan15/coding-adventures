# frozen_string_literal: true

require "minitest/autorun"
require "coding_adventures_css_lexer"

# CSS escapes, non-ASCII identifiers and form feed (CSS Syntax Level 3,
# section 4; code/specs/16-css-parser.md). The grammar is shared with the Rust
# lexer, so these hold wherever the compiled table is current.
class TestCssEscapes < Minitest::Test
  def values(source)
    CodingAdventures::CssLexer.tokenize(source)
      .reject { |token| token.type.to_s == "EOF" }
      .map(&:value)
  end

  def test_escaped_and_non_ascii_identifiers_are_single_tokens
    assert_equal [".", "md\\:flex"], values(".md\\:flex")
    assert_equal [".", "é"], values(".é")
    assert_equal ["\\31 23"], values("\\31 23")
    assert_equal ["10px\\9"], values("10px\\9")
  end

  def test_form_feed_separates_tokens
    assert_equal ["a", "b"], values("a\fb")
  end
end
