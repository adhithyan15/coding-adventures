## Unreleased — strict encoded string input (CLR15)

Reserve MemberRef row 8 for `input_str` and add immutable byte-string arena
handles to the simulator value model. Line reads preserve content bytes exactly,
strip LF/CRLF delimiters, return an empty string at EOF, and remain observable
through a checked read-only accessor. Locals, arguments and returns transport
handles without conflating them with object arrays or integers.

