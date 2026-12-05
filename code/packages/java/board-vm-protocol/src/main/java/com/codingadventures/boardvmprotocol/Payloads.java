package com.codingadventures.boardvmprotocol;

import java.util.Arrays;

/** Immutable semantic values for the BVM09 Slice 1 payload codec. */
public final class Payloads {
    private Payloads() {}

    public record Hello(int minVersion, int maxVersion, String hostName, long hostNonce) {}

    public record HelloAck(int selectedVersion, String boardName, String runtimeName,
                           long hostNonce, long boardNonce, int maxFramePayload) {}

    public record CapabilityDescriptor(int id, int version, int flags, String name) {}

    public record CapsReportHeader(String boardId, String runtimeId, long maxProgramBytes,
                                   int maxStackValues, int maxHandles, boolean supportsStoreProgram,
                                   long capabilityCount, int bytesConsumed) {}

    public record ProgramBegin(int programId, int format, long totalLength, long programCrc32) {}

    public static final class ProgramChunk {
        private final int programId;
        private final long offset;
        private final byte[] bytes;

        public ProgramChunk(int programId, long offset, byte[] bytes, Limits limits) {
            if (limits == null) {
                throw new ProtocolException(ProtocolException.Code.INVALID_ARGUMENT, -1, 0);
            }
            this.programId = programId;
            this.offset = offset;
            this.bytes = copy(bytes, limits.maxPayloadBytes());
        }

        public int programId() {
            return programId;
        }

        public long offset() {
            return offset;
        }

        public byte[] bytes() {
            return copy(bytes, bytes.length);
        }

        int byteCount() {
            return bytes.length;
        }

        byte[] copyBytesWithin(Limits limits) {
            return copy(bytes, limits.maxPayloadBytes());
        }

        @Override
        public boolean equals(Object other) {
            return other instanceof ProgramChunk value && programId == value.programId
                    && offset == value.offset && Arrays.equals(bytes, value.bytes);
        }

        @Override
        public int hashCode() {
            return 31 * (31 * programId + Long.hashCode(offset)) + Arrays.hashCode(bytes);
        }
    }

    public record ProgramEnd(int programId) {}

    public record RunRequest(int programId, int flags, long instructionBudget, long timeBudgetMs) {}

    public record RunReportHeader(int programId, int status, long instructionsExecuted,
                                  long elapsedMs, int stackDepth, int openHandles,
                                  long returnCount, int bytesConsumed) {}

    public record StoreProgram(int programId, int slot, int bootPolicy) {}

    public record ErrorPayload(int code, int requestId, int programId,
                               long bytecodeOffset, String message) {}

    public record Nonce(long value) {}

    public sealed interface Value permits UnitValue, BoolValue, U8Value, U16Value,
            U32Value, I16Value, HandleValue, BytesValue, StringValue {}

    public record UnitValue() implements Value {}
    public record BoolValue(boolean value) implements Value {}
    public record U8Value(int value) implements Value {}
    public record U16Value(int value) implements Value {}
    public record U32Value(long value) implements Value {}
    public record I16Value(short value) implements Value {}
    public record HandleValue(int value) implements Value {}

    public static final class BytesValue implements Value {
        private final byte[] value;

        public BytesValue(byte[] value, Limits limits) {
            if (limits == null) {
                throw new ProtocolException(ProtocolException.Code.INVALID_ARGUMENT, -1, 0);
            }
            this.value = copy(value, limits.maxPayloadBytes());
        }

        public byte[] value() {
            return copy(value, value.length);
        }

        int byteCount() {
            return value.length;
        }

        byte[] copyValueWithin(Limits limits) {
            return copy(value, limits.maxPayloadBytes());
        }

        @Override
        public boolean equals(Object other) {
            return other instanceof BytesValue bytes && Arrays.equals(value, bytes.value);
        }

        @Override
        public int hashCode() {
            return Arrays.hashCode(value);
        }
    }

    public record StringValue(String value) implements Value {}

    private static byte[] copy(byte[] bytes, int maximum) {
        if (bytes == null) {
            throw new ProtocolException(ProtocolException.Code.INVALID_ARGUMENT, -1, 0);
        }
        if (bytes.length > maximum) {
            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, -1, bytes.length);
        }
        return Arrays.copyOf(bytes, bytes.length);
    }
}
