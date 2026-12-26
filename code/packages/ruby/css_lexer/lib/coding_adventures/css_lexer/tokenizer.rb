# frozen_string_literal: true

# ================================================================
# CSS Lexer — Tokenizes CSS Source Code from Ruby
# ================================================================
#
# CSS tokenization is surprisingly complex for what looks like a
# simple language. The main challenges are:
#
#   1. DIMENSION vs NUMBER: "12px" is a single DIMENSION token,
#      not a NUMBER "12" followed by IDENT "px". Priority order
#      in the grammar handles this: DIMENSION comes before NUMBER.
#
#   2. PERCENTAGE vs NUMBER: "50%" is PERCENTAGE, not NUMBER + PERCENT.
#
#   3. FUNCTION vs IDENT: "rgb(" is a FUNCTION token, not IDENT "rgb"
#      followed by LPAREN. Again, grammar priority handles this.
#
#   4. URL tokens: url("...") and url(...) are single URL tokens
#      with different quoting rules.
#
#   5. Custom properties: --variable-name is a CUSTOM_PROPERTY token.
#
#   6. Vendor prefixes: -webkit-something, -moz-something are
#      IDENT tokens with the prefix included.
#
#   7. Unicode ranges: U+0025-00FF for font subsetting.
#
#   8. Selector operators: >, +, ~, |, ^ as part of selectors.
#
# The grammar-driven approach handles all of this: the css.tokens
# file defines the regex patterns in priority order. We just load it.
#
# Usage:
#   tokens = CodingAdventures::CssLexer.tokenize("color: red;")
#   tokens.each { |t| puts "#{t.type}: #{t.value}" }
# ================================================================

require "coding_adventures_grammar_tools"
require "coding_adventures_lexer"

module CodingAdventures
  module CssLexer
    # Path to the grammars directory, relative to this file.
    # Structure:
    #   code/grammars/css.tokens              <-- target
    #   code/packages/ruby/css_lexer/lib/
    #     coding_adventures/css_lexer/
    #       tokenizer.rb                      <-- __dir__
    GRAMMAR_DIR = File.expand_path("../../../../../../grammars", __dir__)
    CSS_TOKENS_PATH = File.join(GRAMMAR_DIR, "css", "css.tokens")
    COMPILED_TOKENS_PATH = File.expand_path("_grammar.rb", __dir__)

    # Stylesheets are network input, so their size is bounded. The numbers
    # match the Rust lexer (specs/16-css-parser.md, "Resource limits"). A
    # source at a limit is accepted; one past it is refused whole. The token
    # limit bounds what is returned, not the time taken to find out.
    MAX_SOURCE_BYTES = 2 * 1024 * 1024
    MAX_TOKENS = 256 * 1024

    BYTE_ORDER_MARK = "\uFEFF"

    def self.token_grammar
      @token_grammar ||= CodingAdventures::GrammarTools.load_token_grammar(COMPILED_TOKENS_PATH)
    end

    # Create a GrammarLexer configured for CSS text. This is the raw lexer:
    # it checks nothing. Untrusted input goes through {tokenize}.
    #
    # Uses the pre-compiled TokenGrammar (embedded as native Ruby data
    # structures in _grammar.rb) instead of reading and parsing css.tokens
    # at runtime.
    #
    # @param source [String] CSS source code to tokenize
    # @return [CodingAdventures::Lexer::GrammarLexer]
    def self.create_css_lexer(source)
      CodingAdventures::Lexer::GrammarLexer.new(source, token_grammar)
    end

    # Tokenize a string of CSS source code into an array of Token objects.
    #
    # This is the main entry point. The returned tokens include:
    #
    # - **DIMENSION** — a number with a unit (e.g., "12px", "1.5em")
    # - **PERCENTAGE** — a number with a percent sign (e.g., "50%")
    # - **FUNCTION** — function name with opening paren (e.g., "rgb(")
    # - **IDENT** — identifier (e.g., "color", "red", "-webkit-box")
    # - **CUSTOM_PROPERTY** — CSS custom property name (e.g., "--color")
    # - **STRING** — quoted string (e.g., '"serif"', "'sans-serif'")
    # - **NUMBER** — bare number (e.g., "0", "12", "3.14")
    # - **HASH** — hash value (e.g., "#fff", "#336699")
    # - **URL** — url token (e.g., 'url("image.png")')
    # - **COLON**, **SEMICOLON**, **LBRACE**, **RBRACE** — punctuation
    # - **AT_KEYWORD** — @-rule keyword (e.g., "@media", "@import")
    # - **COMMENT** — CSS comment /* ... */ (not skipped)
    # - **WHITESPACE** — significant whitespace
    # - **EOF** — end of input
    #
    # One leading byte order mark is removed. Bytes tagged as BINARY or
    # US-ASCII are read as UTF-8; other encodings are converted.
    #
    # @param source [String] CSS source code to tokenize
    # @param max_bytes [Integer] the byte limit, {MAX_SOURCE_BYTES} by default
    # @param max_tokens [Integer] the token limit, {MAX_TOKENS} by default
    # @return [Array<CodingAdventures::Lexer::Token>] the token stream
    # @raise [TypeError] if source is not a String
    # @raise [CodingAdventures::Lexer::LexerError] if source is not valid
    #   text, is over a limit, or holds something
    #   that is not a CSS token
    def self.tokenize(source, max_bytes: MAX_SOURCE_BYTES, max_tokens: MAX_TOKENS)
      tokens = create_css_lexer(validated_text(source, max_bytes)).tokenize
      # The stream always ends with EOF, which is not counted.
      refuse("CSS source has more tokens than the supported limit") if tokens.length > max_tokens + 1
      tokens
    end

    # The source as valid UTF-8 without its byte order mark, or an error.
    def self.validated_text(source, max_bytes)
      raise TypeError, "CSS source must be a String, not #{source.class}" unless source.is_a?(String)

      # Checked first, so that nothing oversized is ever copied or converted.
      refuse("CSS source is larger than the supported limit") if source.bytesize > max_bytes

      text = utf8(source)
      refuse("CSS source is not valid UTF-8") unless text.valid_encoding?

      text.delete_prefix(BYTE_ORDER_MARK)
    end

    def self.utf8(source)
      case source.encoding
      when Encoding::UTF_8 then source
      when Encoding::BINARY, Encoding::US_ASCII then source.dup.force_encoding(Encoding::UTF_8)
      else source.encode(Encoding::UTF_8)
      end
    rescue EncodingError
      refuse("CSS source cannot be converted to UTF-8")
    end

    # A refusal of the whole input points at its start.
    def self.refuse(message)
      raise CodingAdventures::Lexer::LexerError.new(message, line: 1, column: 1)
    end
    private_class_method :validated_text, :utf8, :refuse
  end
end
