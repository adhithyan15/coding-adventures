using CodingAdventures.BoardVmProtocol;

namespace CodingAdventures.BoardVmProtocol.Tests;

/// <summary>Public-API witnesses for branches identified by the PR21706 coverage review.</summary>
public static class PublicCoverageWitnesses
{
    private static void Check(bool condition, string label)
    {
        if (!condition) throw new InvalidOperationException(label);
    }

    private static void Equal<T>(T actual, T expected, string label) where T : notnull
    {
        if (!EqualityComparer<T>.Default.Equals(actual, expected))
            throw new InvalidOperationException($"{label}: got {actual}, expected {expected}");
    }

    private static void Bytes(byte[] actual, byte[] expected, string label) =>
        Check(actual.AsSpan().SequenceEqual(expected), label + ": bytes differ");

    private static ProtocolException Error(Action action, ProtocolErrorCode code, string category, int offset = -1, uint detail = 0)
    {
        try { action(); }
        catch (ProtocolException error)
        {
            Equal(error.Code, code, "error code");
            Equal(error.Category, category, "error category");
            Equal(error.Offset, offset, "error offset");
            Equal(error.Detail, detail, "error detail");
            return error;
        }
        throw new InvalidOperationException($"expected {category}");
    }

    public static void BoardFrameNullPayload() =>
        Error(() => _ = new BoardFrame(1, 0, 1, 1, null!), ProtocolErrorCode.InvalidArgument, "invalid_argument");

    public static void DecodeProgramBeginWithoutLimits()
    {
        var value = PayloadCodec.DecodeProgramBegin([0x34, 0x12, 1, 4, 3, 2, 1, 8, 7, 6, 5], 0, 11);
        Equal(value.ProgramId, (ushort)0x1234, "program id");
        Equal(value.Format, (byte)1, "format");
        Equal(value.TotalLength, 0x01020304u, "total length");
        Equal(value.ProgramCrc32, 0x05060708u, "program crc");
    }

    public static void DecodeProgramEndWithoutLimits() =>
        Equal(PayloadCodec.DecodeProgramEnd([0x34, 0x12], 0, 2).ProgramId, (ushort)0x1234, "program id");

    public static void DecodeStoreProgramWithoutLimits()
    {
        var value = PayloadCodec.DecodeStoreProgram([0x34, 0x12, 1, 2], 0, 4);
        Equal(value.ProgramId, (ushort)0x1234, "program id");
        Equal(value.Slot, (byte)1, "slot");
        Equal(value.BootPolicy, (byte)2, "boot policy");
    }

    public static void DecodePingWithoutLimits() =>
        Equal(PayloadCodec.DecodePing([4, 3, 2, 1], 0, 4).Nonce, 0x01020304u, "ping nonce");

    public static void DecodePongWithoutLimits() =>
        Equal(PayloadCodec.DecodePong([4, 3, 2, 1], 0, 4).Nonce, 0x01020304u, "pong nonce");

    public static void CapsMaximumCountHeader()
    {
        var value = new CapsReportHeader("", "", 0, 0, 0, false, uint.MaxValue);
        var expected = new byte[] { 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0x0f };
        Bytes(PayloadCodec.EncodeCapsHeader(value), expected, "maximum CAPS count");
    }

    public static void ReaderUlebMaximumAndOverflow()
    {
        var maximum = new byte[] { 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0x0f };
        var maximumResult = PayloadCodec.DecodeCapsHeader(maximum, 0, maximum.Length);
        Equal(maximumResult.Value.CapabilityCount, uint.MaxValue, "maximum u32 ULEB");
        Equal(maximumResult.BytesConsumed, 14, "maximum ULEB header extent");
        var overflow = new byte[] { 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0x10 };
        Error(() => PayloadCodec.DecodeCapsHeader(overflow, 0, overflow.Length),
            ProtocolErrorCode.UlebOverflow, "uleb_overflow", 13);
        var nonminimalZero = new byte[] { 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x80, 0x80, 0x80, 0x80, 0 };
        var zeroResult = PayloadCodec.DecodeCapsHeader(nonminimalZero, 0, nonminimalZero.Length);
        Equal(zeroResult.Value.CapabilityCount, 0u, "bounded nonminimal zero");
        Equal(zeroResult.BytesConsumed, 14, "nonminimal ULEB header extent");
    }

    public static void CapsFalseStoreFlag()
    {
        var encoded = PayloadCodec.EncodeCapsHeader(new CapsReportHeader("", "", 0, 0, 0, false, 0));
        Equal(encoded[8], (byte)0, "false store flag");
        var decoded = PayloadCodec.DecodeCapsHeader(encoded, 0, encoded.Length);
        Check(!decoded.Value.SupportsStoreProgram, "decoded store flag is false");
    }

    public static void InvalidProgramBeginFormat() =>
        Error(() => PayloadCodec.EncodeProgramBegin(new ProgramBeginPayload(1, 0, 0, 0)),
            ProtocolErrorCode.UnsupportedValue, "unsupported_value:0", detail: 0);

    public static void InvalidRunRequestFlags() =>
        Error(() => PayloadCodec.EncodeRunRequest(new RunRequestPayload(1, 0x0b, 0, 0)),
            ProtocolErrorCode.ReservedFlags, "reserved_flags:8", detail: 8);

    public static void InvalidRunReportStatus() =>
        Error(() => PayloadCodec.EncodeRunReportHeader(new RunReportHeader(1, 5, 0, 0, 0, 0, 0)),
            ProtocolErrorCode.UnsupportedValue, "unsupported_value:5", detail: 5);

    public static void InvalidStoreBootPolicy() =>
        Error(() => PayloadCodec.EncodeStoreProgram(new StoreProgramPayload(1, 0, 3)),
            ProtocolErrorCode.UnsupportedValue, "unsupported_value:3", detail: 3);

    public static void ErrorDefaultEncoding() =>
        Bytes(PayloadCodec.EncodeError(new ErrorPayload(0, 0, 0, 0, "")), new byte[11], "empty ERROR payload");

    public static void InvalidErrorString()
    {
        Error(() => PayloadCodec.EncodeError(new ErrorPayload(0, 0, 0, 0, null!)),
            ProtocolErrorCode.InvalidArgument, "invalid_argument");
        Error(() => BoardValue.String(null!), ProtocolErrorCode.InvalidArgument, "invalid_argument");
    }

    public static void InvalidLimitsRange()
    {
        Error(() => _ = new ProtocolLimits(-1), ProtocolErrorCode.OutOfRange, "out_of_range");
        Equal(new ProtocolLimits(0).MaxPayloadBytes, 0, "zero limit");
        Equal(new ProtocolLimits(ushort.MaxValue).MaxPayloadBytes, (int)ushort.MaxValue, "maximum limit");
    }

    public static void ProgramChunkNullBytes() =>
        Error(() => _ = new ProgramChunkPayload(1, 0, null!), ProtocolErrorCode.InvalidArgument, "invalid_argument");

    public static void UnitAndBooleanBytesAreNonNullEmpty()
    {
        var unit = BoardValue.Unit().Bytes;
        var boolean = BoardValue.Bool(false).Bytes;
        Check(unit is { Length: 0 }, "unit bytes are non-null and empty");
        Check(boolean is { Length: 0 }, "boolean bytes are non-null and empty");
    }

    public static void BoardValueByteArrayNull() =>
        Error(() => BoardValue.ByteArray(null!), ProtocolErrorCode.InvalidArgument, "invalid_argument");

    public static void ByteArrayLimitPrecedesTruncation()
    {
        var limits = new ProtocolLimits(2);
        Error(() => PayloadCodec.DecodeValue([7, 3], 0, 2, limits),
            ProtocolErrorCode.LimitExceeded, "limit_exceeded", 1, 3);
        Error(() => PayloadCodec.DecodeValue([7, 2], 0, 2, limits),
            ProtocolErrorCode.InputTooShort, "input_too_short", 2);
    }

    public static void StringLimitPrecedesTruncation()
    {
        var limits = new ProtocolLimits(2);
        Error(() => PayloadCodec.DecodeValue([8, 3], 0, 2, limits),
            ProtocolErrorCode.LimitExceeded, "limit_exceeded", 1, 3);
        Error(() => PayloadCodec.DecodeValue([8, 2], 0, 2, limits),
            ProtocolErrorCode.InputTooShort, "input_too_short", 2);
    }

    public static void WriterUlebContinuation() =>
        Bytes(PayloadCodec.EncodeCapsHeader(new CapsReportHeader("", "", 0, 0, 0, false, 128)),
            [0, 0, 0, 0, 0, 0, 0, 0, 0, 0x80, 1], "ULEB 128 continuation");
}
