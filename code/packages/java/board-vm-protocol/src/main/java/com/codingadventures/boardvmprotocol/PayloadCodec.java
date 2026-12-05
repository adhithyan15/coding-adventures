package com.codingadventures.boardvmprotocol;

/** BVM01 payload codecs covered by the BVM09 first conformance slice. */
public final class PayloadCodec {
    private static final int RUN_RESERVED_MASK = 0xF8;

    private PayloadCodec() {}

    public static byte[] encodeHello(Payloads.Hello value, Limits limits) {
        ByteWriter out = writer(value, limits);
        validateU8(value.minVersion(), -1);
        validateU8(value.maxVersion(), -1);
        int hostNameBytes = encodedStringBytes(value.hostName(), limits);
        validateU32(value.hostNonce(), -1);
        requirePayloadBudget(2L + encodedStringSize(hostNameBytes) + 4, limits);
        out.writeU8(value.minVersion());
        out.writeU8(value.maxVersion());
        out.writeString(value.hostName());
        out.writeU32(value.hostNonce());
        return out.toByteArray();
    }

    public static Payloads.Hello decodeHello(byte[] bytes, Limits limits) {
        return decodeHello(bytes, 0, wholeArrayLength(bytes), limits);
    }

    public static Payloads.Hello decodeHello(byte[] bytes, int offset, int length, Limits limits) {
        ByteReader in = reader(bytes, offset, length, limits);
        Payloads.Hello value = new Payloads.Hello(in.readU8(), in.readU8(), in.readString(), in.readU32());
        in.requireEnd();
        return value;
    }

    public static byte[] encodeHelloAck(Payloads.HelloAck value, Limits limits) {
        ByteWriter out = writer(value, limits);
        validateU8(value.selectedVersion(), -1);
        int boardNameBytes = encodedStringBytes(value.boardName(), limits);
        int runtimeNameBytes = encodedStringBytes(value.runtimeName(), limits);
        validateU32(value.hostNonce(), -1);
        validateU32(value.boardNonce(), -1);
        validateU16(value.maxFramePayload(), -1);
        requirePayloadBudget(1L + encodedStringSize(boardNameBytes) + encodedStringSize(runtimeNameBytes)
                + 4 + 4 + 2, limits);
        out.writeU8(value.selectedVersion());
        out.writeString(value.boardName());
        out.writeString(value.runtimeName());
        out.writeU32(value.hostNonce());
        out.writeU32(value.boardNonce());
        out.writeU16(value.maxFramePayload());
        return out.toByteArray();
    }

    public static Payloads.HelloAck decodeHelloAck(byte[] bytes, Limits limits) {
        return decodeHelloAck(bytes, 0, wholeArrayLength(bytes), limits);
    }

    public static Payloads.HelloAck decodeHelloAck(byte[] bytes, int offset, int length, Limits limits) {
        ByteReader in = reader(bytes, offset, length, limits);
        Payloads.HelloAck value = new Payloads.HelloAck(in.readU8(), in.readString(), in.readString(),
                in.readU32(), in.readU32(), in.readU16());
        in.requireEnd();
        return value;
    }

    public static byte[] encodeCapability(Payloads.CapabilityDescriptor value, Limits limits) {
        ByteWriter out = writer(value, limits);
        validateU16(value.id(), -1);
        validateU8(value.version(), -1);
        validateCapabilityFlags(value.flags(), -1);
        int nameBytes = encodedStringBytes(value.name(), limits);
        requirePayloadBudget(2L + 1 + 2 + encodedStringSize(nameBytes), limits);
        out.writeU16(value.id());
        out.writeU8(value.version());
        out.writeU16(value.flags());
        out.writeString(value.name());
        return out.toByteArray();
    }

    public static Payloads.CapabilityDescriptor decodeCapability(byte[] bytes, Limits limits) {
        return decodeCapability(bytes, 0, wholeArrayLength(bytes), limits);
    }

    public static Payloads.CapabilityDescriptor decodeCapability(byte[] bytes, int offset, int length,
            Limits limits) {
        ByteReader in = reader(bytes, offset, length, limits);
        int id = in.readU16();
        int version = in.readU8();
        int flags = in.readU16();
        validateCapabilityFlags(flags, in.position() - 2);
        Payloads.CapabilityDescriptor value = new Payloads.CapabilityDescriptor(id, version, flags,
                in.readString());
        in.requireEnd();
        return value;
    }

    public static byte[] encodeCapsReportHeader(Payloads.CapsReportHeader value, Limits limits) {
        ByteWriter out = writer(value, limits);
        int boardIdBytes = encodedStringBytes(value.boardId(), limits);
        int runtimeIdBytes = encodedStringBytes(value.runtimeId(), limits);
        validateU32(value.maxProgramBytes(), -1);
        validateU8(value.maxStackValues(), -1);
        validateU8(value.maxHandles(), -1);
        validateU32(value.capabilityCount(), -1);
        requirePayloadBudget(encodedStringSize(boardIdBytes) + encodedStringSize(runtimeIdBytes)
                + 4 + 1 + 1 + 1 + ulebSize(value.capabilityCount()), limits);
        out.writeString(value.boardId());
        out.writeString(value.runtimeId());
        out.writeU32(value.maxProgramBytes());
        out.writeU8(value.maxStackValues());
        out.writeU8(value.maxHandles());
        out.writeBoolean(value.supportsStoreProgram());
        out.writeUleb32(value.capabilityCount());
        return out.toByteArray();
    }

    /** Parses only the fixed CAPS_REPORT header and returns the count and consumed extent. */
    public static Payloads.CapsReportHeader decodeCapsReportHeader(byte[] bytes, Limits limits) {
        return decodeCapsReportHeader(bytes, 0, wholeArrayLength(bytes), limits);
    }

    public static Payloads.CapsReportHeader decodeCapsReportHeader(byte[] bytes, int offset, int length,
            Limits limits) {
        ByteReader in = reader(bytes, offset, length, limits);
        int start = offset;
        String boardId = in.readString();
        String runtimeId = in.readString();
        long maxProgramBytes = in.readU32();
        int maxStackValues = in.readU8();
        int maxHandles = in.readU8();
        boolean supportsStoreProgram = in.readBoolean();
        long count = in.readUleb32().value();
        return new Payloads.CapsReportHeader(boardId, runtimeId, maxProgramBytes, maxStackValues,
                maxHandles, supportsStoreProgram, count, in.consumedFrom(start));
    }

    public static byte[] encodeProgramBegin(Payloads.ProgramBegin value, Limits limits) {
        ByteWriter out = writer(value, limits);
        validateU16(value.programId(), -1);
        validateU8(value.format(), -1);
        validateProgramFormat(value.format(), -1);
        validateU32(value.totalLength(), -1);
        validateU32(value.programCrc32(), -1);
        out.writeU16(value.programId());
        out.writeU8(value.format());
        out.writeU32(value.totalLength());
        out.writeU32(value.programCrc32());
        return out.toByteArray();
    }

    public static Payloads.ProgramBegin decodeProgramBegin(byte[] bytes, Limits limits) {
        return decodeProgramBegin(bytes, 0, wholeArrayLength(bytes), limits);
    }

    public static Payloads.ProgramBegin decodeProgramBegin(byte[] bytes, int offset, int length,
            Limits limits) {
        ByteReader in = reader(bytes, offset, length, limits);
        int id = in.readU16();
        int format = in.readU8();
        validateProgramFormat(format, in.position() - 1);
        Payloads.ProgramBegin value = new Payloads.ProgramBegin(id, format, in.readU32(), in.readU32());
        in.requireEnd();
        return value;
    }

    public static byte[] encodeProgramChunk(Payloads.ProgramChunk value, Limits limits) {
        requireValueAndLimits(value, limits);
        validateU16(value.programId(), -1);
        validateU32(value.offset(), -1);
        long encodedSize = 2L + 4 + ulebSize(value.byteCount()) + value.byteCount();
        requirePayloadBudget(encodedSize, limits);
        byte[] chunkBytes = value.copyBytesWithin(limits);
        ByteWriter out = writer(value, limits);
        out.writeU16(value.programId());
        out.writeU32(value.offset());
        out.writeByteArray(chunkBytes);
        return out.toByteArray();
    }

    public static Payloads.ProgramChunk decodeProgramChunk(byte[] bytes, Limits limits) {
        return decodeProgramChunk(bytes, 0, wholeArrayLength(bytes), limits);
    }

    public static Payloads.ProgramChunk decodeProgramChunk(byte[] bytes, int offset, int length,
            Limits limits) {
        ByteReader in = reader(bytes, offset, length, limits);
        int id = in.readU16();
        long bytecodeOffset = in.readU32();
        byte[] chunk = in.readByteArray();
        in.requireEnd();
        return new Payloads.ProgramChunk(id, bytecodeOffset, chunk, limits);
    }

    public static byte[] encodeProgramEnd(Payloads.ProgramEnd value, Limits limits) {
        ByteWriter out = writer(value, limits);
        validateU16(value.programId(), -1);
        out.writeU16(value.programId());
        return out.toByteArray();
    }

    public static Payloads.ProgramEnd decodeProgramEnd(byte[] bytes, Limits limits) {
        return decodeProgramEnd(bytes, 0, wholeArrayLength(bytes), limits);
    }

    public static Payloads.ProgramEnd decodeProgramEnd(byte[] bytes, int offset, int length, Limits limits) {
        ByteReader in = reader(bytes, offset, length, limits);
        Payloads.ProgramEnd value = new Payloads.ProgramEnd(in.readU16());
        in.requireEnd();
        return value;
    }

    public static byte[] encodeRunRequest(Payloads.RunRequest value, Limits limits) {
        ByteWriter out = writer(value, limits);
        validateU16(value.programId(), -1);
        validateU8(value.flags(), -1);
        validateRunFlags(value.flags(), -1);
        validateU32(value.instructionBudget(), -1);
        validateU32(value.timeBudgetMs(), -1);
        out.writeU16(value.programId());
        out.writeU8(value.flags());
        out.writeU32(value.instructionBudget());
        out.writeU32(value.timeBudgetMs());
        return out.toByteArray();
    }

    public static Payloads.RunRequest decodeRunRequest(byte[] bytes, Limits limits) {
        return decodeRunRequest(bytes, 0, wholeArrayLength(bytes), limits);
    }

    public static Payloads.RunRequest decodeRunRequest(byte[] bytes, int offset, int length, Limits limits) {
        ByteReader in = reader(bytes, offset, length, limits);
        int id = in.readU16();
        int flags = in.readU8();
        validateRunFlags(flags, in.position() - 1);
        Payloads.RunRequest value = new Payloads.RunRequest(id, flags, in.readU32(), in.readU32());
        in.requireEnd();
        return value;
    }

    /** Parses only the fixed RUN_REPORT header; return values remain for a later aggregate decoder. */
    public static Payloads.RunReportHeader decodeRunReportHeader(byte[] bytes, Limits limits) {
        return decodeRunReportHeader(bytes, 0, wholeArrayLength(bytes), limits);
    }

    public static Payloads.RunReportHeader decodeRunReportHeader(byte[] bytes, int offset, int length,
            Limits limits) {
        ByteReader in = reader(bytes, offset, length, limits);
        int start = offset;
        int programId = in.readU16();
        int status = in.readU8();
        validateRunStatus(status, in.position() - 1);
        long instructions = in.readU32();
        long elapsed = in.readU32();
        int stackDepth = in.readU8();
        int openHandles = in.readU8();
        long returnCount = in.readUleb32().value();
        return new Payloads.RunReportHeader(programId, status, instructions, elapsed, stackDepth,
                openHandles, returnCount, in.consumedFrom(start));
    }

    public static byte[] encodeRunReportHeader(Payloads.RunReportHeader value, Limits limits) {
        ByteWriter out = writer(value, limits);
        validateU16(value.programId(), -1);
        validateU8(value.status(), -1);
        validateRunStatus(value.status(), -1);
        validateU32(value.instructionsExecuted(), -1);
        validateU32(value.elapsedMs(), -1);
        validateU8(value.stackDepth(), -1);
        validateU8(value.openHandles(), -1);
        validateU32(value.returnCount(), -1);
        out.writeU16(value.programId());
        out.writeU8(value.status());
        out.writeU32(value.instructionsExecuted());
        out.writeU32(value.elapsedMs());
        out.writeU8(value.stackDepth());
        out.writeU8(value.openHandles());
        out.writeUleb32(value.returnCount());
        return out.toByteArray();
    }

    public static byte[] encodeStoreProgram(Payloads.StoreProgram value, Limits limits) {
        ByteWriter out = writer(value, limits);
        validateU16(value.programId(), -1);
        validateU8(value.slot(), -1);
        validateU8(value.bootPolicy(), -1);
        validateBootPolicy(value.bootPolicy(), -1);
        out.writeU16(value.programId());
        out.writeU8(value.slot());
        out.writeU8(value.bootPolicy());
        return out.toByteArray();
    }

    public static Payloads.StoreProgram decodeStoreProgram(byte[] bytes, Limits limits) {
        return decodeStoreProgram(bytes, 0, wholeArrayLength(bytes), limits);
    }

    public static Payloads.StoreProgram decodeStoreProgram(byte[] bytes, int offset, int length,
            Limits limits) {
        ByteReader in = reader(bytes, offset, length, limits);
        int id = in.readU16();
        int slot = in.readU8();
        int policy = in.readU8();
        validateBootPolicy(policy, in.position() - 1);
        Payloads.StoreProgram value = new Payloads.StoreProgram(id, slot, policy);
        in.requireEnd();
        return value;
    }

    public static byte[] encodeError(Payloads.ErrorPayload value, Limits limits) {
        ByteWriter out = writer(value, limits);
        validateU16(value.code(), -1);
        validateU16(value.requestId(), -1);
        validateU16(value.programId(), -1);
        validateU32(value.bytecodeOffset(), -1);
        int messageBytes = encodedStringBytes(value.message(), limits);
        requirePayloadBudget(2L + 2 + 2 + 4 + encodedStringSize(messageBytes), limits);
        out.writeU16(value.code());
        out.writeU16(value.requestId());
        out.writeU16(value.programId());
        out.writeU32(value.bytecodeOffset());
        out.writeString(value.message());
        return out.toByteArray();
    }

    public static Payloads.ErrorPayload decodeError(byte[] bytes, Limits limits) {
        return decodeError(bytes, 0, wholeArrayLength(bytes), limits);
    }

    public static Payloads.ErrorPayload decodeError(byte[] bytes, int offset, int length, Limits limits) {
        ByteReader in = reader(bytes, offset, length, limits);
        Payloads.ErrorPayload value = new Payloads.ErrorPayload(in.readU16(), in.readU16(), in.readU16(),
                in.readU32(), in.readString());
        in.requireEnd();
        return value;
    }

    public static byte[] encodePing(Payloads.Nonce value, Limits limits) {
        ByteWriter out = writer(value, limits);
        validateU32(value.value(), -1);
        out.writeU32(value.value());
        return out.toByteArray();
    }

    public static Payloads.Nonce decodePing(byte[] bytes, Limits limits) {
        return decodePing(bytes, 0, wholeArrayLength(bytes), limits);
    }

    public static Payloads.Nonce decodePing(byte[] bytes, int offset, int length, Limits limits) {
        return decodeNonce(bytes, offset, length, limits);
    }

    public static byte[] encodePong(Payloads.Nonce value, Limits limits) {
        return encodePing(value, limits);
    }

    public static Payloads.Nonce decodePong(byte[] bytes, Limits limits) {
        return decodePong(bytes, 0, wholeArrayLength(bytes), limits);
    }

    public static Payloads.Nonce decodePong(byte[] bytes, int offset, int length, Limits limits) {
        return decodeNonce(bytes, offset, length, limits);
    }

    public static byte[] encodeValue(Payloads.Value value, Limits limits) {
        ByteWriter out = writer(value, limits);
        validateValue(value, limits);
        if (value instanceof Payloads.UnitValue) {
            out.writeU8(0);
        } else if (value instanceof Payloads.BoolValue item) {
            out.writeU8(1);
            out.writeBoolean(item.value());
        } else if (value instanceof Payloads.U8Value item) {
            out.writeU8(2);
            out.writeU8(item.value());
        } else if (value instanceof Payloads.U16Value item) {
            out.writeU8(3);
            out.writeU16(item.value());
        } else if (value instanceof Payloads.U32Value item) {
            out.writeU8(4);
            out.writeU32(item.value());
        } else if (value instanceof Payloads.I16Value item) {
            out.writeU8(5);
            out.writeI16(item.value());
        } else if (value instanceof Payloads.HandleValue item) {
            out.writeU8(6);
            out.writeU16(item.value());
        } else if (value instanceof Payloads.BytesValue item) {
            byte[] valueBytes = item.copyValueWithin(limits);
            out.writeU8(7);
            out.writeByteArray(valueBytes);
        } else if (value instanceof Payloads.StringValue item) {
            out.writeU8(8);
            out.writeString(item.value());
        } else {
            throw new ProtocolException(ProtocolException.Code.UNSUPPORTED_VALUE, 0, -1);
        }
        return out.toByteArray();
    }

    public static Payloads.Value decodeValue(byte[] bytes, Limits limits) {
        return decodeValue(bytes, 0, wholeArrayLength(bytes), limits);
    }

    public static Payloads.Value decodeValue(byte[] bytes, int offset, int length, Limits limits) {
        ByteReader in = reader(bytes, offset, length, limits);
        Payloads.Value value = readValue(in);
        in.requireEnd();
        return value;
    }

    static Payloads.Value readValue(ByteReader in) {
        int tag = in.readU8();
        return switch (tag) {
            case 0 -> new Payloads.UnitValue();
            case 1 -> new Payloads.BoolValue(in.readBoolean());
            case 2 -> new Payloads.U8Value(in.readU8());
            case 3 -> new Payloads.U16Value(in.readU16());
            case 4 -> new Payloads.U32Value(in.readU32());
            case 5 -> new Payloads.I16Value(in.readI16());
            case 6 -> new Payloads.HandleValue(in.readU16());
            case 7 -> new Payloads.BytesValue(in.readByteArray(), in.limits());
            case 8 -> new Payloads.StringValue(in.readString());
            default -> throw new ProtocolException(ProtocolException.Code.UNSUPPORTED_VALUE,
                    in.position() - 1, tag);
        };
    }

    private static Payloads.Nonce decodeNonce(byte[] bytes, int offset, int length, Limits limits) {
        ByteReader in = reader(bytes, offset, length, limits);
        Payloads.Nonce value = new Payloads.Nonce(in.readU32());
        in.requireEnd();
        return value;
    }

    private static void requireValueAndLimits(Object value, Limits limits) {
        if (value == null || limits == null) {
            throw new ProtocolException(ProtocolException.Code.INVALID_ARGUMENT, -1, 0);
        }
    }

    private static ByteWriter writer(Object value, Limits limits) {
        requireValueAndLimits(value, limits);
        return new ByteWriter(limits);
    }

    private static int ulebSize(int value) {
        int size = 1;
        while ((value >>>= 7) != 0) {
            size++;
        }
        return size;
    }

    private static int ulebSize(long value) {
        int size = 1;
        while ((value >>>= 7) != 0) {
            size++;
        }
        return size;
    }

    private static int encodedStringBytes(String value, Limits limits) {
        return ByteWriter.utf8Length(value, limits);
    }

    private static long encodedStringSize(int byteLength) {
        return (long) ulebSize(byteLength) + byteLength;
    }

    private static void requirePayloadBudget(long encodedSize, Limits limits) {
        if (encodedSize > limits.maxPayloadBytes()) {
            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, -1, encodedSize);
        }
    }

    private static int wholeArrayLength(byte[] bytes) {
        if (bytes == null) {
            throw new ProtocolException(ProtocolException.Code.INVALID_ARGUMENT, -1, 0);
        }
        return bytes.length;
    }

    private static ByteReader reader(byte[] bytes, int offset, int length, Limits limits) {
        return new ByteReader(bytes, offset, length, limits);
    }

    private static void validateCapabilityFlags(int flags, int offset) {
        if (flags < 0 || flags > 0xFFFF) {
            throw new ProtocolException(ProtocolException.Code.OUT_OF_RANGE, offset, flags);
        }
    }

    private static void validateProgramFormat(int format, int offset) {
        if (format != 1) {
            throw new ProtocolException(ProtocolException.Code.UNSUPPORTED_VALUE, offset, format);
        }
    }

    private static void validateU8(int value, int offset) {
        if (value < 0 || value > 0xFF) {
            throw new ProtocolException(ProtocolException.Code.OUT_OF_RANGE, offset, value);
        }
    }

    private static void validateU16(int value, int offset) {
        if (value < 0 || value > 0xFFFF) {
            throw new ProtocolException(ProtocolException.Code.OUT_OF_RANGE, offset, value);
        }
    }

    private static void validateU32(long value, int offset) {
        if (value < 0 || value > 0xFFFF_FFFFL) {
            throw new ProtocolException(ProtocolException.Code.OUT_OF_RANGE, offset, value);
        }
    }

    private static void validateValue(Payloads.Value value, Limits limits) {
        if (value instanceof Payloads.U8Value item) {
            validateU8(item.value(), -1);
        } else if (value instanceof Payloads.U16Value item) {
            validateU16(item.value(), -1);
        } else if (value instanceof Payloads.U32Value item) {
            validateU32(item.value(), -1);
        } else if (value instanceof Payloads.HandleValue item) {
            validateU16(item.value(), -1);
        } else if (value instanceof Payloads.BytesValue item) {
            long encodedSize = 1L + ulebSize(item.byteCount()) + item.byteCount();
            requirePayloadBudget(encodedSize, limits);
        } else if (value instanceof Payloads.StringValue item) {
            int stringBytes = encodedStringBytes(item.value(), limits);
            requirePayloadBudget(1L + encodedStringSize(stringBytes), limits);
        }
    }

    private static void validateRunFlags(int flags, int offset) {
        if (flags < 0 || flags > 0xFF) {
            throw new ProtocolException(ProtocolException.Code.OUT_OF_RANGE, offset, flags);
        }
        if ((flags & RUN_RESERVED_MASK) != 0) {
            throw new ProtocolException(ProtocolException.Code.RESERVED_FLAGS, offset,
                    flags & RUN_RESERVED_MASK);
        }
    }

    private static void validateRunStatus(int status, int offset) {
        validateU8(status, offset);
        if (status > 4) {
            throw new ProtocolException(ProtocolException.Code.UNSUPPORTED_VALUE, offset, status);
        }
    }

    private static void validateBootPolicy(int policy, int offset) {
        validateU8(policy, offset);
        if (policy > 2) {
            throw new ProtocolException(ProtocolException.Code.UNSUPPORTED_VALUE, offset, policy);
        }
    }
}
