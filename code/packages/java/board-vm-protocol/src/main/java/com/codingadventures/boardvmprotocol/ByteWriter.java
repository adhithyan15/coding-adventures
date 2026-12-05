package com.codingadventures.boardvmprotocol;

import java.nio.ByteBuffer;
import java.nio.CharBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

/** Package-local bounded output builder. */
final class ByteWriter {
    private final Limits limits;
    private byte[] bytes = new byte[0];
    private int size;

    ByteWriter(Limits limits) {
        if (limits == null) {
            throw new ProtocolException(ProtocolException.Code.INVALID_ARGUMENT, -1, 0);
        }
        this.limits = limits;
    }

    int size() {
        return size;
    }

    void writeU8(int value) {
        if (value < 0 || value > 0xFF) {
            throw new ProtocolException(ProtocolException.Code.OUT_OF_RANGE, size, value);
        }
        ensure(1);
        bytes[size++] = (byte) value;
    }

    void writeU16(int value) {
        if (value < 0 || value > 0xFFFF) {
            throw new ProtocolException(ProtocolException.Code.OUT_OF_RANGE, size, value);
        }
        writeU8(value & 0xFF);
        writeU8((value >>> 8) & 0xFF);
    }

    void writeU32(long value) {
        if (value < 0 || value > 0xFFFF_FFFFL) {
            throw new ProtocolException(ProtocolException.Code.OUT_OF_RANGE, size, value);
        }
        writeU8((int) value & 0xFF);
        writeU8((int) (value >>> 8) & 0xFF);
        writeU8((int) (value >>> 16) & 0xFF);
        writeU8((int) (value >>> 24) & 0xFF);
    }

    void writeI16(int value) {
        if (value < Short.MIN_VALUE || value > Short.MAX_VALUE) {
            throw new ProtocolException(ProtocolException.Code.OUT_OF_RANGE, size, value);
        }
        writeU16(value & 0xFFFF);
    }

    void writeBoolean(boolean value) {
        writeU8(value ? 1 : 0);
    }

    void writeUleb32(long value) {
        byte[] encoded = Uleb128.encodeU32(value);
        writeBytes(encoded);
    }

    void writeBytes(byte[] value) {
        if (value == null) {
            throw new ProtocolException(ProtocolException.Code.INVALID_ARGUMENT, size, 0);
        }
        ensure(value.length);
        System.arraycopy(value, 0, bytes, size, value.length);
        size += value.length;
    }

    void writeByteArray(byte[] value) {
        if (value == null) {
            throw new ProtocolException(ProtocolException.Code.INVALID_ARGUMENT, size, 0);
        }
        if (value.length > limits.maxPayloadBytes()) {
            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, size, value.length);
        }
        int prefixLength = ulebSize(value.length);
        ensure(prefixLength + value.length);
        writeUleb32(value.length);
        writeBytes(value);
    }

    void writeString(String value) {
        int encodedLength = utf8Length(value, limits);
        int prefixLength = ulebSize(encodedLength);
        ensure(prefixLength + encodedLength);
        byte[] encoded = encodeUtf8(value, limits);
        writeUleb32(encoded.length);
        writeBytes(encoded);
    }

    byte[] toByteArray() {
        return Arrays.copyOf(bytes, size);
    }

    static byte[] encodeUtf8(String value, Limits limits) {
        int size = utf8Length(value, limits);
        try {
            ByteBuffer encoded = StandardCharsets.UTF_8.newEncoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .onUnmappableCharacter(CodingErrorAction.REPORT)
                    .encode(CharBuffer.wrap(value));
            if (encoded.remaining() != size) {
                throw new ProtocolException(ProtocolException.Code.INVALID_UTF8, -1, encoded.remaining());
            }
            byte[] result = new byte[size];
            encoded.get(result);
            return result;
        } catch (CharacterCodingException error) {
            throw new ProtocolException(ProtocolException.Code.INVALID_UTF8, -1, 0);
        }
    }

    static int utf8Length(String value, Limits limits) {
        if (value == null || limits == null) {
            throw new ProtocolException(ProtocolException.Code.INVALID_ARGUMENT, -1, 0);
        }
        long byteLength = 0;
        for (int i = 0; i < value.length(); i++) {
            char current = value.charAt(i);
            if (current <= 0x7F) {
                byteLength++;
            } else if (current <= 0x7FF) {
                byteLength += 2;
            } else if (Character.isHighSurrogate(current)) {
                if (i + 1 >= value.length() || !Character.isLowSurrogate(value.charAt(i + 1))) {
                    throw new ProtocolException(ProtocolException.Code.INVALID_UTF8, i, current);
                }
                byteLength += 4;
                i++;
            } else if (Character.isLowSurrogate(current)) {
                throw new ProtocolException(ProtocolException.Code.INVALID_UTF8, i, current);
            } else {
                byteLength += 3;
            }
            if (byteLength > limits.maxStringBytes()) {
                throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, i, byteLength);
            }
        }
        return Limits.checkedBound(byteLength);
    }

    private static int ulebSize(int value) {
        int size = 1;
        while ((value >>>= 7) != 0) {
            size++;
        }
        return size;
    }

    private void ensure(int additional) {
        long needed = (long) size + additional;
        if (needed > limits.maxPayloadBytes()) {
            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, size, needed);
        }
        if (needed > bytes.length) {
            int grown = Math.min(limits.maxPayloadBytes(), Math.max(32, bytes.length));
            while (grown < needed) {
                long next = (long) grown * 2;
                grown = Limits.checkedBound(Math.min(next, limits.maxPayloadBytes()));
            }
            bytes = Arrays.copyOf(bytes, grown);
        }
    }
}
