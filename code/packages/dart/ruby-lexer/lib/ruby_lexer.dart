/// Stateful Ruby lexer driven by a TOML-encoded state machine.
library;

export 'package:coding_adventures_lexer/lexer.dart'
    show
        Token,
        TokenType,
        TOKEN_CONTEXT_KEYWORD,
        TOKEN_PRECEDED_BY_NEWLINE,
        TOKEN_PRECEDED_BY_SPACE,
        TOKEN_SYNTHETIC;

export 'src/grammar_data.dart';
export 'src/lex_state.dart';
export 'src/machine.dart';
export 'src/oracle.dart';
export 'src/ruby_1_8_states.dart';
export 'src/ruby_lexer.dart';
