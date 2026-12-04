package com.codingadventures.boardvmprotocol;

import java.nio.ByteBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;

/** Package-local cursor with checked reads and bounded copies. */
final class ByteReader {
    private final byte[] input;
    private final int limit;
    private final Limits limits;
    private int cursor;

    ByteReader(byte[] input, int offset, int length, Limits limits) {
        Bounds.check(input, offset, length);
        if (limits == null) {
            throw new ProtocolException(ProtocolException.Code.INVALID_ARGUMENT, -1, 0);
        }
        if (length > limits.maxPayloadBytes()) {
            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, offset, length);
        }
        this.input = input;
        this.cursor = offset;
        this.limit = offset + length;
        this.limits = limits;
    }

    Limits limits() {
        return limits;
    }

    int position() {
        return cursor;
    }

    int consumedFrom(int start) {
        return cursor - start;
    }

    int remaining() {
        return limit - cursor;
    }

    int readU8() {
        require(1);
        return Byte.toUnsignedInt(input[cursor++]);
    }

    int readU16() {
        int low = readU8();
        return low | readU8() << 8;
    }

    long readU32() {
        long b0 = readU8();
        long b1 = readU8();
        long b2 = readU8();
        long b3 = readU8();
        return b0 | b1 << 8 | b2 << 16 | b3 << 24;
    }

    short readI16() {
        return (short) readU16();
    }

    boolean readBoolean() {
        int value = readU8();
        if (value > 1) {
            throw new ProtocolException(ProtocolException.Code.INVALID_BOOL, cursor - 1, value);
        }
        return value == 1;
    }

    Uleb128.Decoding readUleb32() {
        Uleb128.Decoding decoded = Uleb128.decodeU32(input, cursor, remaining());
        cursor += decoded.bytesConsumed();
        return decoded;
    }

    byte[] readBytes(int length) {
        if (length < 0 || length > limits.maxPayloadBytes()) {
            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, cursor, length);
        }
        require(length);
        byte[] result = new byte[length];
        System.arraycopy(input, cursor, result, 0, length);
        cursor += length;
        return result;
    }

    byte[] readByteArray() {
        long length = readUleb32().value();
        if (length > limits.maxPayloadBytes() || length > Integer.MAX_VALUE) {
            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, cursor, length);
        }
        require(length);
        return readBytes((int) length);
    }

    String readString() {
        long byteLength = readUleb32().value();
        if (byteLength > limits.maxStringBytes() || byteLength > Integer.MAX_VALUE) {
            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, cursor, byteLength);
        }
        require(byteLength);
        try {
            String decoded = StandardCharsets.UTF_8.newDecoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .onUnmappableCharacter(CodingErrorAction.REPORT)
                    .decode(ByteBuffer.wrap(input, cursor, (int) byteLength)).toString();
            cursor += (int) byteLength;
            return decoded;
        } catch (CharacterCodingException error) {
            throw new ProtocolException(ProtocolException.Code.INVALID_UTF8, cursor, 0);
        }
    }

    void requireEnd() {
        if (remaining() != 0) {
            throw new ProtocolException(ProtocolException.Code.TRAILING_BYTES, cursor, remaining());
        }
    }

    private void require(long amount) {
        Bounds.requireRemaining(remaining(), amount, cursor);
    }
}
