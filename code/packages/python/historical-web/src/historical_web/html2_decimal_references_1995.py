"""Decode HTML 2.0 decimal character references from an in-memory text run."""

_ASCII_ZERO = ord("0")
_ASCII_NINE = ord("9")
_MAX_DOCUMENT_POSITION = 255
_SGML_NAME_CONTINUATION = frozenset(
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789.-"
)


def _is_assigned_html2_position(value: int) -> bool:
    """Return whether RFC 1866 assigns this HTML document character position."""
    return value in (9, 10, 13) or 32 <= value <= 126 or 160 <= value <= 255


def decode_html2_decimal_references_1995(source: str) -> str:
    """Decode decimal numeric references from the RFC 1866 document set.

    This one-pass transform preserves all nonnumeric text. It does not decode
    named entities, tokenize markup, or normalize source characters.
    """
    if type(source) is not str:
        raise TypeError("source must be an exact built-in str")

    output: list[str] = []
    cursor = 0

    while cursor < len(source):
        opening = source.find("&#", cursor)
        if opening < 0:
            output.append(source[cursor:])
            break

        output.append(source[cursor:opening])
        digit_start = opening + 2
        if digit_start >= len(source) or not (
            _ASCII_ZERO <= ord(source[digit_start]) <= _ASCII_NINE
        ):
            # RFC 1866 recognizes an ampersand-number only when # is followed
            # immediately by a digit. Hex-looking and bare forms stay literal.
            output.append("&#")
            cursor = digit_start
            continue

        value = 0
        end = digit_start
        while end < len(source):
            digit_value = ord(source[end]) - _ASCII_ZERO
            if not 0 <= digit_value <= _ASCII_NINE - _ASCII_ZERO:
                break
            # Guard before the multiply and add. Leading zeroes do not grow
            # value, so references of arbitrary width remain safe to scan.
            if value > (_MAX_DOCUMENT_POSITION - digit_value) // 10:
                raise ValueError("decimal reference exceeds the HTML 2.0 character set")
            value = value * 10 + digit_value
            end += 1

        if end < len(source) and source[end] == ";":
            end += 1
        elif end < len(source) and source[end] in _SGML_NAME_CONTINUATION:
            raise ValueError(
                "decimal reference requires a semicolon before a name character"
            )

        if not _is_assigned_html2_position(value):
            raise ValueError(
                "decimal reference names an unused HTML 2.0 character position"
            )

        output.append(chr(value))
        cursor = end

    return "".join(output)
