using System.Buffers.Binary;

namespace CodingAdventures.BoardVmProtocol;

// All decoders start with one checked slice and then read through Reader. A
// length-delimited field must prove both its configured cap and remaining
// bytes before ToArray or UTF-8 decoding. Encoders first derive a lower bound
// from UTF-16 code-unit counts, then compute the exact UTF-8 output size, so
// neither an unbounded scan nor a payload-sized output allocation happens
// before the configured budget is known to fit.
/// <summary>Encodes and decodes the BVM01 typed payloads using bounded slices.</summary>
public static class PayloadCodec
{
    /// <summary>Decodes the Hello payload using the BVM01 field layout.</summary>
    /// <param name="input">Source array containing the payload slice.</param>
    /// <param name="offset">Start of the payload slice.</param>
    /// <param name="length">Length of the payload slice.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>The decoded payload value; header decoders report bytes consumed where their result type requires it.</returns>
    /// <exception cref="ProtocolException">The slice, field values, UTF-8, or configured limits are invalid.</exception>
    public static HelloPayload DecodeHello(byte[] input, int offset, int length, ProtocolLimits? limits = null)
    {
        var r = new Reader(input, offset, length, limits ?? new ProtocolLimits());
        var value = new HelloPayload(r.U8(), r.U8(), r.String(), r.U32());
        r.End();
        return value;
    }

    /// <summary>Decodes the HelloAck payload using the BVM01 field layout.</summary>
    /// <param name="input">Source array containing the payload slice.</param>
    /// <param name="offset">Start of the payload slice.</param>
    /// <param name="length">Length of the payload slice.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>The decoded payload value; header decoders report bytes consumed where their result type requires it.</returns>
    /// <exception cref="ProtocolException">The slice, field values, UTF-8, or configured limits are invalid.</exception>
    public static HelloAckPayload DecodeHelloAck(byte[] input, int offset, int length, ProtocolLimits? limits = null)
    {
        var r = new Reader(input, offset, length, limits ?? new ProtocolLimits());
        var value = new HelloAckPayload(r.U8(), r.String(), r.String(), r.U32(), r.U32(), r.U16());
        r.End();
        return value;
    }

    /// <summary>Decodes the Capability payload using the BVM01 field layout.</summary>
    /// <param name="input">Source array containing the payload slice.</param>
    /// <param name="offset">Start of the payload slice.</param>
    /// <param name="length">Length of the payload slice.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>The decoded payload value; header decoders report bytes consumed where their result type requires it.</returns>
    /// <exception cref="ProtocolException">The slice, field values, UTF-8, or configured limits are invalid.</exception>
    public static CapabilityDescriptor DecodeCapability(byte[] input, int offset, int length, ProtocolLimits? limits = null)
    {
        var r = new Reader(input, offset, length, limits ?? new ProtocolLimits());
        var value = new CapabilityDescriptor(r.U16(), r.U8(), r.U16(), r.String());
        r.End();
        return value;
    }

    /// <summary>Decodes the CapsHeader payload using the BVM01 field layout.</summary>
    /// <param name="input">Source array containing the payload slice.</param>
    /// <param name="offset">Start of the payload slice.</param>
    /// <param name="length">Length of the payload slice.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>The decoded payload value; header decoders report bytes consumed where their result type requires it.</returns>
    /// <exception cref="ProtocolException">The slice, field values, UTF-8, or configured limits are invalid.</exception>
    public static DecodeResult<CapsReportHeader> DecodeCapsHeader(byte[] input, int offset, int length, ProtocolLimits? limits = null)
    {
        var r = new Reader(input, offset, length, limits ?? new ProtocolLimits());
        var board = r.String();
        var runtime = r.String();
        var maxBytes = r.U32();
        var stack = r.U8();
        var handles = r.U8();
        var store = r.Bool();
        var count = r.Uleb();
        return new DecodeResult<CapsReportHeader>(new CapsReportHeader(board, runtime, maxBytes, stack, handles, store, count), r.Consumed);
    }

    /// <summary>Decodes the ProgramBegin payload using the BVM01 field layout.</summary>
    /// <param name="input">Source array containing the payload slice.</param>
    /// <param name="offset">Start of the payload slice.</param>
    /// <param name="length">Length of the payload slice.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>The decoded payload value; header decoders report bytes consumed where their result type requires it.</returns>
    /// <exception cref="ProtocolException">The slice, field values, UTF-8, or configured limits are invalid.</exception>
    public static ProgramBeginPayload DecodeProgramBegin(byte[] input, int offset, int length, ProtocolLimits? limits = null)
    {
        var r = new Reader(input, offset, length, limits ?? new ProtocolLimits());
        var id = r.U16();
        var format = r.U8();
        if (format != 1) throw new ProtocolException(ProtocolErrorCode.UnsupportedValue, offset + r.Consumed - 1, format);
        var value = new ProgramBeginPayload(id, format, r.U32(), r.U32());
        r.End();
        return value;
    }

    /// <summary>Decodes the ProgramChunk payload using the BVM01 field layout.</summary>
    /// <param name="input">Source array containing the payload slice.</param>
    /// <param name="offset">Start of the payload slice.</param>
    /// <param name="length">Length of the payload slice.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>The decoded payload value; header decoders report bytes consumed where their result type requires it.</returns>
    /// <exception cref="ProtocolException">The slice, field values, UTF-8, or configured limits are invalid.</exception>
    public static ProgramChunkPayload DecodeProgramChunk(byte[] input, int offset, int length, ProtocolLimits? limits = null)
    {
        var l = limits ?? new ProtocolLimits();
        var r = new Reader(input, offset, length, l);
        var value = ProgramChunkPayload.FromOwned(r.U16(), r.U32(), r.ByteArray(), l);
        r.End();
        return value;
    }

    /// <summary>Decodes the ProgramEnd payload using the BVM01 field layout.</summary>
    /// <param name="input">Source array containing the payload slice.</param>
    /// <param name="offset">Start of the payload slice.</param>
    /// <param name="length">Length of the payload slice.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>The decoded payload value; header decoders report bytes consumed where their result type requires it.</returns>
    /// <exception cref="ProtocolException">The slice, field values, UTF-8, or configured limits are invalid.</exception>
    public static ProgramEndPayload DecodeProgramEnd(byte[] input, int offset, int length, ProtocolLimits? limits = null)
    {
        var r = new Reader(input, offset, length, limits ?? new ProtocolLimits());
        var value = new ProgramEndPayload(r.U16());
        r.End();
        return value;
    }

    /// <summary>Decodes the RunRequest payload using the BVM01 field layout.</summary>
    /// <param name="input">Source array containing the payload slice.</param>
    /// <param name="offset">Start of the payload slice.</param>
    /// <param name="length">Length of the payload slice.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>The decoded payload value; header decoders report bytes consumed where their result type requires it.</returns>
    /// <exception cref="ProtocolException">The slice, field values, UTF-8, or configured limits are invalid.</exception>
    public static RunRequestPayload DecodeRunRequest(byte[] input, int offset, int length, ProtocolLimits? limits = null)
    {
        var r = new Reader(input, offset, length, limits ?? new ProtocolLimits());
        var id = r.U16();
        var flags = r.U8();
        if ((flags & 0xf8) != 0) throw new ProtocolException(ProtocolErrorCode.ReservedFlags, offset + r.Consumed - 1, (uint)(flags & 0xf8));
        var value = new RunRequestPayload(id, flags, r.U32(), r.U32());
        r.End();
        return value;
    }

    /// <summary>Decodes the RunReportHeader payload using the BVM01 field layout.</summary>
    /// <param name="input">Source array containing the payload slice.</param>
    /// <param name="offset">Start of the payload slice.</param>
    /// <param name="length">Length of the payload slice.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>The decoded payload value; header decoders report bytes consumed where their result type requires it.</returns>
    /// <exception cref="ProtocolException">The slice, field values, UTF-8, or configured limits are invalid.</exception>
    public static DecodeResult<RunReportHeader> DecodeRunReportHeader(byte[] input, int offset, int length, ProtocolLimits? limits = null)
    {
        var r = new Reader(input, offset, length, limits ?? new ProtocolLimits());
        var id = r.U16();
        var status = r.U8();
        if (status > 4) throw new ProtocolException(ProtocolErrorCode.UnsupportedValue, offset + r.Consumed - 1, status);
        var value = new RunReportHeader(id, status, r.U32(), r.U32(), r.U8(), r.U8(), r.Uleb());
        return new DecodeResult<RunReportHeader>(value, r.Consumed);
    }

    /// <summary>Decodes the StoreProgram payload using the BVM01 field layout.</summary>
    /// <param name="input">Source array containing the payload slice.</param>
    /// <param name="offset">Start of the payload slice.</param>
    /// <param name="length">Length of the payload slice.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>The decoded payload value; header decoders report bytes consumed where their result type requires it.</returns>
    /// <exception cref="ProtocolException">The slice, field values, UTF-8, or configured limits are invalid.</exception>
    public static StoreProgramPayload DecodeStoreProgram(byte[] input, int offset, int length, ProtocolLimits? limits = null)
    {
        var r = new Reader(input, offset, length, limits ?? new ProtocolLimits());
        var id = r.U16(); var slot = r.U8(); var policyOffset = offset + r.Consumed; var policy = r.U8();
        if (policy > 2) throw new ProtocolException(ProtocolErrorCode.UnsupportedValue, policyOffset, policy);
        var value = new StoreProgramPayload(id, slot, policy);
        r.End();
        return value;
    }

    /// <summary>Decodes the Error payload using the BVM01 field layout.</summary>
    /// <param name="input">Source array containing the payload slice.</param>
    /// <param name="offset">Start of the payload slice.</param>
    /// <param name="length">Length of the payload slice.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>The decoded payload value; header decoders report bytes consumed where their result type requires it.</returns>
    /// <exception cref="ProtocolException">The slice, field values, UTF-8, or configured limits are invalid.</exception>
    public static ErrorPayload DecodeError(byte[] input, int offset, int length, ProtocolLimits? limits = null)
    {
        var r = new Reader(input, offset, length, limits ?? new ProtocolLimits());
        var value = new ErrorPayload(r.U16(), r.U16(), r.U16(), r.U32(), r.String());
        r.End();
        return value;
    }

    /// <summary>Decodes one Ping payload containing a four-byte little-endian nonce.</summary>
    /// <param name="input">Source array containing the payload slice.</param>
    /// <param name="offset">Start of the payload slice.</param>
    /// <param name="length">Length of the payload slice.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>The decoded Ping value after consuming the exact slice.</returns>
    /// <exception cref="ProtocolException">The slice is not exactly four bytes or violates the configured limits.</exception>
    public static PingPayload DecodePing(byte[] input, int offset, int length, ProtocolLimits? limits = null)
    {
        var r = new Reader(input, offset, length, limits ?? new ProtocolLimits());
        var value = new PingPayload(r.U32());
        r.End();
        return value;
    }

    /// <summary>Decodes one Pong payload containing a four-byte little-endian nonce.</summary>
    /// <param name="input">Source array containing the payload slice.</param>
    /// <param name="offset">Start of the payload slice.</param>
    /// <param name="length">Length of the payload slice.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>The decoded Pong value after consuming the exact slice.</returns>
    /// <exception cref="ProtocolException">The slice is not exactly four bytes or violates the configured limits.</exception>
    public static PongPayload DecodePong(byte[] input, int offset, int length, ProtocolLimits? limits = null)
    {
        var r = new Reader(input, offset, length, limits ?? new ProtocolLimits());
        var value = new PongPayload(r.U32());
        r.End();
        return value;
    }

    /// <summary>Decodes the Value payload using the BVM01 field layout.</summary>
    /// <param name="input">Source array containing the payload slice.</param>
    /// <param name="offset">Start of the payload slice.</param>
    /// <param name="length">Length of the payload slice.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>The decoded payload value; header decoders report bytes consumed where their result type requires it.</returns>
    /// <exception cref="ProtocolException">The slice, field values, UTF-8, or configured limits are invalid.</exception>
    public static BoardValue DecodeValue(byte[] input, int offset, int length, ProtocolLimits? limits = null)
    {
        var l = limits ?? new ProtocolLimits();
        var r = new Reader(input, offset, length, l);
        var tag = r.U8();
        BoardValue value = tag switch
        {
            0 => BoardValue.Unit(),
            1 => BoardValue.Bool(r.Bool()),
            2 => BoardValue.U8(r.U8()),
            3 => BoardValue.U16(r.U16()),
            4 => BoardValue.U32(r.U32()),
            5 => BoardValue.I16(r.I16()),
            6 => BoardValue.Handle(r.U16()),
            7 => BoardValue.FromOwnedBytes(r.ByteArray(), l),
            8 => BoardValue.String(r.String(), l),
            _ => throw new ProtocolException(ProtocolErrorCode.UnsupportedValue, offset, tag)
        };
        r.End();
        return value;
    }

    /// <summary>Encodes the Hello payload using the BVM01 field layout.</summary>
    /// <param name="value">Payload value to encode.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>A newly allocated payload byte array.</returns>
    /// <exception cref="ProtocolException">A field value or configured limit is invalid.</exception>
    public static byte[] EncodeHello(HelloPayload value, ProtocolLimits? limits = null)
    {
        Require(value);
        var l = limits ?? new ProtocolLimits();
        CheckStringMinimumBudget(l, 7, value.HostName);
        var nameBytes = StrictByteCount(value.HostName, l.MaxPayloadBytes);
        var size = checked(2 + FieldSize(nameBytes) + 4);
        l.CheckPayloadLength(size);
        var output = new byte[size];
        var w = new Writer(output);
        w.U8(value.MinVersion); w.U8(value.MaxVersion); w.String(value.HostName, nameBytes); w.U32(value.HostNonce);
        return output;
    }

    /// <summary>Encodes the HelloAck payload using the BVM01 field layout.</summary>
    /// <param name="value">Payload value to encode.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>A newly allocated payload byte array.</returns>
    /// <exception cref="ProtocolException">A field value or configured limit is invalid.</exception>
    public static byte[] EncodeHelloAck(HelloAckPayload value, ProtocolLimits? limits = null)
    {
        Require(value);
        var l = limits ?? new ProtocolLimits();
        CheckStringMinimumBudget(l, 13, value.BoardName, value.RuntimeName);
        var board = StrictByteCount(value.BoardName, l.MaxPayloadBytes); var runtime = StrictByteCount(value.RuntimeName, l.MaxPayloadBytes);
        var size = checked(FieldSize(board) + FieldSize(runtime) + 1 + 4 + 4 + 2);
        l.CheckPayloadLength(size);
        var output = new byte[size]; var w = new Writer(output);
        w.U8(value.SelectedVersion); w.String(value.BoardName, board); w.String(value.RuntimeName, runtime);
        w.U32(value.HostNonce); w.U32(value.BoardNonce); w.U16(value.MaxFramePayload);
        return output;
    }

    /// <summary>Encodes the Capability payload using the BVM01 field layout.</summary>
    /// <param name="value">Payload value to encode.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>A newly allocated payload byte array.</returns>
    /// <exception cref="ProtocolException">A field value or configured limit is invalid.</exception>
    public static byte[] EncodeCapability(CapabilityDescriptor value, ProtocolLimits? limits = null)
    {
        Require(value); var l = limits ?? new ProtocolLimits();
        CheckStringMinimumBudget(l, 6, value.Name);
        var name = StrictByteCount(value.Name, l.MaxPayloadBytes);
        var size = checked(2 + 1 + 2 + FieldSize(name)); l.CheckPayloadLength(size);
        var output = new byte[size]; var w = new Writer(output);
        w.U16(value.Id); w.U8(value.Version); w.U16(value.Flags); w.String(value.Name, name);
        return output;
    }

    /// <summary>Encodes the CapsHeader payload using the BVM01 field layout.</summary>
    /// <param name="value">Payload value to encode.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>A newly allocated payload byte array.</returns>
    /// <exception cref="ProtocolException">A field value or configured limit is invalid.</exception>
    public static byte[] EncodeCapsHeader(CapsReportHeader value, ProtocolLimits? limits = null)
    {
        Require(value); var l = limits ?? new ProtocolLimits();
        var minimumFixed = checked(9 + UlebSize(value.CapabilityCount));
        CheckStringMinimumBudget(l, minimumFixed, value.BoardId, value.RuntimeId);
        var board = StrictByteCount(value.BoardId, l.MaxPayloadBytes); var runtime = StrictByteCount(value.RuntimeId, l.MaxPayloadBytes);
        var size = checked(FieldSize(board) + FieldSize(runtime) + 4 + 1 + 1 + 1 + UlebSize(value.CapabilityCount)); l.CheckPayloadLength(size);
        var output = new byte[size]; var w = new Writer(output);
        w.String(value.BoardId, board); w.String(value.RuntimeId, runtime); w.U32(value.MaxProgramBytes);
        w.U8(value.MaxStackValues); w.U8(value.MaxHandles); w.U8(value.SupportsStoreProgram ? (byte)1 : (byte)0); w.Uleb(value.CapabilityCount);
        return output;
    }

    /// <summary>Encodes the ProgramBegin payload using the BVM01 field layout.</summary>
    /// <param name="value">Payload value to encode.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>A newly allocated payload byte array.</returns>
    /// <exception cref="ProtocolException">A field value or configured limit is invalid.</exception>
    public static byte[] EncodeProgramBegin(ProgramBeginPayload value, ProtocolLimits? limits = null)
    {
        Require(value); if (value.Format != 1) throw new ProtocolException(ProtocolErrorCode.UnsupportedValue, detail: value.Format);
        var size = 11; Check(size, limits); var output = new byte[size]; var w = new Writer(output);
        w.U16(value.ProgramId); w.U8(value.Format); w.U32(value.TotalLength); w.U32(value.ProgramCrc32); return output;
    }

    /// <summary>Encodes the ProgramChunk payload using the BVM01 field layout.</summary>
    /// <param name="value">Payload value to encode.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>A newly allocated payload byte array.</returns>
    /// <exception cref="ProtocolException">A field value or configured limit is invalid.</exception>
    public static byte[] EncodeProgramChunk(ProgramChunkPayload value, ProtocolLimits? limits = null)
    {
        Require(value); var size = checked(6 + FieldSize(value.BytesSpan.Length)); Check(size, limits);
        var output = new byte[size]; var w = new Writer(output); w.U16(value.ProgramId); w.U32(value.Offset); w.ByteArray(value.BytesSpan); return output;
    }

    /// <summary>Encodes the ProgramEnd payload using the BVM01 field layout.</summary>
    /// <param name="value">Payload value to encode.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>A newly allocated payload byte array.</returns>
    /// <exception cref="ProtocolException">A field value or configured limit is invalid.</exception>
    public static byte[] EncodeProgramEnd(ProgramEndPayload value, ProtocolLimits? limits = null)
    {
        Require(value); Check(2, limits); var output = new byte[2]; BinaryPrimitives.WriteUInt16LittleEndian(output, value.ProgramId); return output;
    }

    /// <summary>Encodes the RunRequest payload using the BVM01 field layout.</summary>
    /// <param name="value">Payload value to encode.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>A newly allocated payload byte array.</returns>
    /// <exception cref="ProtocolException">A field value or configured limit is invalid.</exception>
    public static byte[] EncodeRunRequest(RunRequestPayload value, ProtocolLimits? limits = null)
    {
        Require(value); if ((value.Flags & 0xf8) != 0) throw new ProtocolException(ProtocolErrorCode.ReservedFlags, detail: (uint)(value.Flags & 0xf8));
        Check(11, limits); var output = new byte[11]; var w = new Writer(output);
        w.U16(value.ProgramId); w.U8(value.Flags); w.U32(value.InstructionBudget); w.U32(value.TimeBudgetMs); return output;
    }

    /// <summary>Encodes the RunReportHeader payload using the BVM01 field layout.</summary>
    /// <param name="value">Payload value to encode.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>A newly allocated payload byte array.</returns>
    /// <exception cref="ProtocolException">A field value or configured limit is invalid.</exception>
    public static byte[] EncodeRunReportHeader(RunReportHeader value, ProtocolLimits? limits = null)
    {
        Require(value); if (value.Status > 4) throw new ProtocolException(ProtocolErrorCode.UnsupportedValue, detail: value.Status);
        var size = checked(2 + 1 + 4 + 4 + 1 + 1 + UlebSize(value.ReturnCount)); Check(size, limits);
        var output = new byte[size]; var w = new Writer(output); w.U16(value.ProgramId); w.U8(value.Status); w.U32(value.InstructionsExecuted);
        w.U32(value.ElapsedMs); w.U8(value.StackDepth); w.U8(value.OpenHandles); w.Uleb(value.ReturnCount); return output;
    }

    /// <summary>Encodes the StoreProgram payload using the BVM01 field layout.</summary>
    /// <param name="value">Payload value to encode.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>A newly allocated payload byte array.</returns>
    /// <exception cref="ProtocolException">A field value or configured limit is invalid.</exception>
    public static byte[] EncodeStoreProgram(StoreProgramPayload value, ProtocolLimits? limits = null)
    {
        Require(value); if (value.BootPolicy > 2) throw new ProtocolException(ProtocolErrorCode.UnsupportedValue, detail: value.BootPolicy);
        Check(4, limits); var output = new byte[4]; var w = new Writer(output);
        w.U16(value.ProgramId); w.U8(value.Slot); w.U8(value.BootPolicy); return output;
    }

    /// <summary>Encodes the Error payload using the BVM01 field layout.</summary>
    /// <param name="value">Payload value to encode.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>A newly allocated payload byte array.</returns>
    /// <exception cref="ProtocolException">A field value or configured limit is invalid.</exception>
    public static byte[] EncodeError(ErrorPayload value, ProtocolLimits? limits = null)
    {
        Require(value); var l = limits ?? new ProtocolLimits();
        CheckStringMinimumBudget(l, 11, value.Message);
        var message = StrictByteCount(value.Message, l.MaxPayloadBytes);
        var size = checked(2 + 2 + 2 + 4 + FieldSize(message)); l.CheckPayloadLength(size);
        var output = new byte[size]; var w = new Writer(output); w.U16(value.Code); w.U16(value.RequestId); w.U16(value.ProgramId);
        w.U32(value.BytecodeOffset); w.String(value.Message, message); return output;
    }

    /// <summary>Encodes the Ping payload using the BVM01 field layout.</summary>
    /// <param name="value">Payload value to encode.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>A newly allocated payload byte array.</returns>
    /// <exception cref="ProtocolException">A field value or configured limit is invalid.</exception>
    public static byte[] EncodePing(PingPayload value, ProtocolLimits? limits = null)
    {
        Require(value); Check(4, limits); var output = new byte[4]; BinaryPrimitives.WriteUInt32LittleEndian(output, value.Nonce); return output;
    }

    /// <summary>Encodes the Pong payload using the BVM01 field layout.</summary>
    /// <param name="value">Payload value to encode.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>A newly allocated payload byte array.</returns>
    /// <exception cref="ProtocolException">A field value or configured limit is invalid.</exception>
    public static byte[] EncodePong(PongPayload value, ProtocolLimits? limits = null)
    {
        Require(value); Check(4, limits); var output = new byte[4]; BinaryPrimitives.WriteUInt32LittleEndian(output, value.Nonce); return output;
    }

    /// <summary>Encodes the Value payload using the BVM01 field layout.</summary>
    /// <param name="value">Payload value to encode.</param>
    /// <param name="limits">Optional configured size limits.</param>
    /// <returns>A newly allocated payload byte array.</returns>
    /// <exception cref="ProtocolException">A field value or configured limit is invalid.</exception>
    public static byte[] EncodeValue(BoardValue value, ProtocolLimits? limits = null)
    {
        Require(value); var l = limits ?? new ProtocolLimits();
        var stringBytes = value.Kind == ValueKind.String
            ? StrictByteCount(value.Text, l.MaxPayloadBytes, minimumFixedBytes: 2)
            : 0;
        var length = value.Kind switch
        {
            ValueKind.Unit => 1,
            ValueKind.Bool or ValueKind.U8 => 2,
            ValueKind.U16 or ValueKind.Handle or ValueKind.I16 => 3,
            ValueKind.U32 => 5,
            ValueKind.Bytes => checked(1 + FieldSize(value.BytesSpan.Length)),
            ValueKind.String => checked(1 + FieldSize(stringBytes)),
            _ => throw new ProtocolException(ProtocolErrorCode.UnsupportedValue, detail: (uint)value.Kind)
        };
        l.CheckPayloadLength(length);
        var output = new byte[length]; var w = new Writer(output); w.U8((byte)value.Kind);
        switch (value.Kind)
        {
            case ValueKind.Unit: break;
            case ValueKind.Bool: w.U8(value.Boolean ? (byte)1 : (byte)0); break;
            case ValueKind.U8: w.U8((byte)value.Number); break;
            case ValueKind.U16: case ValueKind.Handle: w.U16((ushort)value.Number); break;
            case ValueKind.U32: w.U32((uint)value.Number); break;
            case ValueKind.I16: w.I16(value.Signed); break;
            case ValueKind.Bytes: w.ByteArray(value.BytesSpan); break;
            case ValueKind.String: w.String(value.Text!, stringBytes); break;
            default: throw new ProtocolException(ProtocolErrorCode.UnsupportedValue, detail: (uint)value.Kind);
        }
        return output;
    }

    internal static void CheckStringValue(string? value, ProtocolLimits? limits = null)
    {
        var l = limits ?? new ProtocolLimits();
        CheckStringMinimumBudget(l, 2, value);
        var byteCount = StrictByteCount(value, l.MaxPayloadBytes, minimumFixedBytes: 2);
        Check(checked(1 + FieldSize(byteCount)), l);
    }

    internal static void CheckProgramChunkBytesLength(int length, ProtocolLimits? limits = null)
    {
        if (length < 0) throw new ProtocolException(ProtocolErrorCode.InvalidArgument);
        Check(checked(6 + FieldSize(length)), limits);
    }

    internal static void CheckByteValueLength(int length, ProtocolLimits? limits = null)
    {
        if (length < 0) throw new ProtocolException(ProtocolErrorCode.InvalidArgument);
        Check(checked(1 + FieldSize(length)), limits);
    }

    private static int StrictByteCount(string? value, int maxBytes, int minimumFixedBytes = 0)
    {
        if (value is null) throw new ProtocolException(ProtocolErrorCode.InvalidArgument);
        // Every valid UTF-16 code unit contributes at least one UTF-8 byte.
        // This cheap lower bound rejects oversized input before the strict
        // scalar scan, while keeping that scan bounded by the wire limit.
        if ((long)value.Length + minimumFixedBytes > maxBytes)
            throw new ProtocolException(ProtocolErrorCode.LimitExceeded, detail: (uint)Math.Min((long)value.Length + minimumFixedBytes, uint.MaxValue));
        try { return new System.Text.UTF8Encoding(false, true).GetByteCount(value); }
        catch (System.Text.EncoderFallbackException) { throw new ProtocolException(ProtocolErrorCode.InvalidUtf8); }
    }

    private static void CheckStringMinimumBudget(ProtocolLimits limits, int fixedAndPrefixBytes, params string?[] values)
    {
        long minimum = fixedAndPrefixBytes;
        foreach (var value in values)
        {
            if (value is null) throw new ProtocolException(ProtocolErrorCode.InvalidArgument);
            minimum += value.Length;
        }
        if (minimum > limits.MaxPayloadBytes)
            throw new ProtocolException(ProtocolErrorCode.LimitExceeded, detail: (uint)Math.Min(minimum, uint.MaxValue));
    }

    private static int FieldSize(int contentLength) => checked(BoardVmCodec.EncodeUleb((uint)contentLength).Length + contentLength);
    private static int UlebSize(uint value) => BoardVmCodec.EncodeUleb(value).Length;
    private static void Check(int size, ProtocolLimits? limits) => (limits ?? new ProtocolLimits()).CheckPayloadLength(size);

    private static void Require(object? value)
    {
        if (value is null) throw new ProtocolException(ProtocolErrorCode.InvalidArgument);
    }

    private ref struct Reader
    {
        private readonly ReadOnlySpan<byte> _span;
        private readonly int _base;
        private readonly ProtocolLimits _limits;
        private int _position;

        public Reader(byte[] input, int offset, int length, ProtocolLimits limits)
        {
            _span = BoardVmCodec.CheckedSlice(input, offset, length, limits);
            _base = offset;
            _limits = limits;
            _position = 0;
        }

        public int Consumed => _position;
        private int Remaining => _span.Length - _position;

        private ReadOnlySpan<byte> Take(int count)
        {
            if (count < 0 || count > Remaining)
                throw new ProtocolException(ProtocolErrorCode.InputTooShort, _base + _position);
            var result = _span.Slice(_position, count);
            _position += count;
            return result;
        }

        public byte U8() => Take(1)[0];
        public ushort U16() => BinaryPrimitives.ReadUInt16LittleEndian(Take(2));
        public uint U32() => BinaryPrimitives.ReadUInt32LittleEndian(Take(4));
        public short I16() => BinaryPrimitives.ReadInt16LittleEndian(Take(2));

        public bool Bool()
        {
            var offset = _base + _position;
            var value = U8();
            if (value > 1) throw new ProtocolException(ProtocolErrorCode.InvalidBool, offset, value);
            return value == 1;
        }

        public uint Uleb()
        {
            uint value = 0;
            for (var index = 0; index < 5; index++)
            {
                if (Remaining == 0) throw new ProtocolException(ProtocolErrorCode.TruncatedUleb, _base + _position);
                var next = U8();
                if (index == 4 && next > 0x0f) throw new ProtocolException(ProtocolErrorCode.UlebOverflow, _base + _position - 1);
                value |= (uint)(next & 0x7f) << (index * 7);
                if (next < 0x80) return value;
            }
            throw new ProtocolException(ProtocolErrorCode.UlebOverflow, _base + _position - 1);
        }

        public byte[] ByteArray()
        {
            var sizeOffset = _base + _position;
            var size = Uleb();
            if (size > _limits.MaxPayloadBytes) throw new ProtocolException(ProtocolErrorCode.LimitExceeded, sizeOffset, size);
            // The cap alone is not enough: a small declaration may still be
            // truncated. Prove body availability before copying any bytes.
            if (size > (uint)Remaining) throw new ProtocolException(ProtocolErrorCode.InputTooShort, _base + _position);
            return Take(checked((int)size)).ToArray();
        }

        public string String()
        {
            var sizeOffset = _base + _position;
            var size = Uleb();
            if (size > _limits.MaxPayloadBytes) throw new ProtocolException(ProtocolErrorCode.LimitExceeded, sizeOffset, size);
            // Validate availability before decoding so malformed strings do
            // not allocate a byte array or pass through replacement UTF-8.
            if (size > (uint)Remaining) throw new ProtocolException(ProtocolErrorCode.InputTooShort, _base + _position);
            var bytesAt = _base + _position;
            return BoardVmCodec.DecodeStrictUtf8(Take(checked((int)size)), bytesAt);
        }

        public void End()
        {
            if (Remaining != 0) throw new ProtocolException(ProtocolErrorCode.TrailingBytes, _base + _position);
        }
    }

    private ref struct Writer
    {
        private readonly Span<byte> _output;
        private int _position;

        public Writer(Span<byte> output) { _output = output; _position = 0; }
        public void U8(byte value) => _output[_position++] = value;
        public void U16(ushort value) { BinaryPrimitives.WriteUInt16LittleEndian(_output[_position..], value); _position += 2; }
        public void U32(uint value) { BinaryPrimitives.WriteUInt32LittleEndian(_output[_position..], value); _position += 4; }
        public void I16(short value) { BinaryPrimitives.WriteInt16LittleEndian(_output[_position..], value); _position += 2; }
        public void Uleb(uint value)
        {
            do
            {
                var next = (byte)(value & 0x7f); value >>= 7;
                if (value != 0) next |= 0x80;
                U8(next);
            } while (value != 0);
        }
        public void ByteArray(ReadOnlySpan<byte> value) { Uleb((uint)value.Length); value.CopyTo(_output[_position..]); _position += value.Length; }
        public void String(string value, int byteCount)
        {
            Uleb((uint)byteCount);
            var target = _output.Slice(_position, byteCount);
            new System.Text.UTF8Encoding(false, true).GetBytes(value.AsSpan(), target);
            _position += byteCount;
        }
    }
}
