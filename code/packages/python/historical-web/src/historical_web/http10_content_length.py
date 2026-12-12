"""One bounded HTTP/1.0 Content-Length value from RFC 1945 section 10.4."""

_MAX_CONTENT_LENGTH = (1 << 63) - 1
_ASCII_ZERO = 0x30
_ASCII_NINE = 0x39
_SP = 0x20
_HT = 0x09


def parse_http10_content_length(value: bytes) -> int:
    """Parse one decimal Content-Length value with optional outer SP and HT.

    Only the value bytes are interpreted. This function does not resolve
    duplicate fields or determine message framing.
    """
    if type(value) is not bytes:
        raise TypeError("value must be an exact built-in bytes value")

    start = 0
    end = len(value)
    while start < end and value[start] in (_SP, _HT):
        start += 1
    while end > start and value[end - 1] in (_SP, _HT):
        end -= 1
    if start == end:
        raise ValueError("Content-Length must contain at least one digit")

    result = 0
    for index in range(start, end):
        octet = value[index]
        if octet < _ASCII_ZERO or octet > _ASCII_NINE:
            raise ValueError("Content-Length must contain only ASCII digits")
        digit = octet - _ASCII_ZERO
        if result > (_MAX_CONTENT_LENGTH - digit) // 10:
            raise ValueError("Content-Length exceeds the signed 64-bit teaching limit")
        result = result * 10 + digit
    return result
