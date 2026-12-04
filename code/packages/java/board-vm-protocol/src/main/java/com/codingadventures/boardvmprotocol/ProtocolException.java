package com.codingadventures.boardvmprotocol;

import java.io.Serial;

/** Typed, payload-free codec failure. */
public final class ProtocolException extends RuntimeException {
    @Serial
    private static final long serialVersionUID = 1L;

    public enum Code {
        INPUT_TOO_SHORT("input_too_short"),
        MISSING_TERMINATOR("missing_terminator"),
        INVALID_COBS("invalid_cobs"),
        TRUNCATED_ULEB("truncated_uleb"),
        ULEB_OVERFLOW("uleb_overflow"),
        PAYLOAD_LENGTH_MISMATCH("payload_length_mismatch"),
        BAD_CRC("bad_crc"),
        UNSUPPORTED_VERSION("unsupported_version"),
        RESERVED_FLAGS("reserved_flags"),
        INVALID_UTF8("invalid_utf8"),
        TRAILING_BYTES("trailing_bytes"),
        UNSUPPORTED_VALUE("unsupported_value"),
        INVALID_BOOL("invalid_bool"),
        LIMIT_EXCEEDED("limit_exceeded"),
        INVALID_ARGUMENT("invalid_argument"),
        OUT_OF_RANGE("out_of_range");

        private final String token;

        Code(String token) {
            this.token = token;
        }

        public String token() {
            return token;
        }
    }

    private final Code code;
    private final int offset;
    private final long detail;

    public ProtocolException(Code code, int offset, long detail) {
        super(message(code, offset, detail));
        this.code = code;
        this.offset = offset;
        this.detail = detail;
    }

    public Code code() {
        return code;
    }

    public int offset() {
        return offset;
    }

    public long detail() {
        return detail;
    }

    /** Stable BVM09-compatible category spelling. */
    public String category() {
        if (code == Code.UNSUPPORTED_VERSION || code == Code.RESERVED_FLAGS
                || code == Code.UNSUPPORTED_VALUE || code == Code.INVALID_BOOL) {
            return code.token() + ":" + Long.toUnsignedString(detail);
        }
        return code.token();
    }

    private static String message(Code code, int offset, long detail) {
        String at = offset < 0 ? "" : " at offset " + offset;
        if (code == Code.UNSUPPORTED_VERSION || code == Code.RESERVED_FLAGS
                || code == Code.UNSUPPORTED_VALUE || code == Code.INVALID_BOOL) {
            return code.token() + " (" + Long.toUnsignedString(detail) + ")" + at;
        }
        return code.token() + at;
    }
}
