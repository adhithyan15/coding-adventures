using System.Buffers.Binary;
using System.Text;

namespace CodingAdventures.BoardVmProtocol;

/// <summary>Provides bounded BVM01 frame and wire-format primitives.</summary>
public static class BoardVmCodec
{
    private static readonly UTF8Encoding StrictUtf8 = new(false, true);

    /// <summary>Computes CRC-16/CCITT-FALSE over the supplied bytes.</summary>
    /// <param name="bytes">Bytes covered by the checksum.</param>
    /// <returns>The 16-bit checksum.</returns>
    public static ushort Crc16(ReadOnlySpan<byte> bytes)
    {
        ushort crc = 0xffff;
        foreach (var value in bytes)
        {
            crc ^= (ushort)(value << 8);
            for (var bit = 0; bit < 8; bit++)
                crc = (ushort)((crc & 0x8000) != 0 ? (crc << 1) ^ 0x1021 : crc << 1);
        }
        return crc;
    }

    /// <summary>Encodes an unsigned 32-bit value as ULEB128.</summary>
    /// <param name="value">Value to encode.</param>
    /// <returns>A newly allocated canonical encoding.</returns>
    public static byte[] EncodeUleb(uint value)
    {
        Span<byte> scratch = stackalloc byte[5];
        var count = 0;
        do
        {
            var next = (byte)(value & 0x7f);
            value >>= 7;
            if (value != 0) next |= 0x80;
            scratch[count++] = next;
        } while (value != 0);
        return scratch[..count].ToArray();
    }

    /// <summary>Decodes one bounded u32 ULEB128 value from an array slice.</summary>
    /// <param name="input">Source array.</param><param name="offset">Slice start.</param><param name="length">Slice length.</param><param name="limits">Optional configured limits.</param>
    /// <returns>The value and bytes consumed relative to <paramref name="offset"/>.</returns>
    /// <exception cref="ProtocolException">The slice or ULEB128 encoding is invalid or truncated.</exception>
    public static DecodeResult<uint> DecodeUleb(byte[] input, int offset, int length, ProtocolLimits? limits = null)
    {
        var span = CheckedSlice(input, offset, length, limits ?? new ProtocolLimits(), enforcePayloadCap: false);
        uint value = 0;
        for (var index = 0; index < Math.Min(span.Length, 5); index++)
        {
            var next = span[index];
            if (index == 4 && next > 0x0f)
                throw new ProtocolException(ProtocolErrorCode.UlebOverflow, offset + index);
            value |= (uint)(next & 0x7f) << (7 * index);
            if (next < 0x80)
                return new DecodeResult<uint>(value, index + 1);
        }
        // A fifth continuation byte is rejected in-loop as overflow; falling
        // through therefore means the input ended before byte five.
        throw new ProtocolException(ProtocolErrorCode.TruncatedUleb, offset + span.Length);
    }

    /// <summary>COBS-encodes raw bytes without appending the frame delimiter.</summary>
    /// <param name="raw">Raw bytes to encode.</param><param name="limits">Optional size limits.</param>
    /// <returns>A newly allocated COBS encoding.</returns>
    /// <exception cref="ProtocolException">The raw input size exceeds configured limits.</exception>
    public static byte[] CobsEncode(ReadOnlySpan<byte> raw, ProtocolLimits? limits = null)
    {
        var effective = limits ?? new ProtocolLimits();
        if (raw.Length > effective.MaxRawBytes)
            throw new ProtocolException(ProtocolErrorCode.LimitExceeded, detail: (uint)raw.Length);
        // MaxWireBytes is the COBS worst-case bound derived from MaxRawBytes;
        // the raw-length check above makes this exact allocation safe.
        var output = new byte[checked(raw.Length + raw.Length / 254 + 1)];
        var read = 0;
        var write = 1;
        var codeIndex = 0;
        byte code = 1;
        while (read < raw.Length)
        {
            if (raw[read] == 0)
            {
                output[codeIndex] = code;
                codeIndex = write++;
                code = 1;
                read++;
            }
            else
            {
                output[write++] = raw[read++];
                code++;
                if (code == 0xff)
                {
                    output[codeIndex] = code;
                    if (read == raw.Length)
                        return output[..write];
                    codeIndex = write++;
                    code = 1;
                }
            }
        }
        output[codeIndex] = code;
        return output[..write];
    }

    /// <summary>Decodes a COBS block without a trailing zero delimiter.</summary>
    /// <param name="encoded">COBS block to decode.</param><param name="limits">Optional size limits.</param>
    /// <returns>The decoded bytes.</returns>
    /// <exception cref="ProtocolException">The block is invalid or exceeds configured limits.</exception>
    public static byte[] CobsDecode(ReadOnlySpan<byte> encoded, ProtocolLimits? limits = null)
    {
        var effective = limits ?? new ProtocolLimits();
        if ((long)encoded.Length + 1 > effective.MaxWireBytes)
            throw new ProtocolException(ProtocolErrorCode.LimitExceeded, detail: (uint)encoded.Length);
        if (encoded.IsEmpty)
            throw new ProtocolException(ProtocolErrorCode.InvalidCobs);
        var output = new byte[Math.Min(encoded.Length, effective.MaxRawBytes)];
        var read = 0;
        var write = 0;
        while (read < encoded.Length)
        {
            var code = encoded[read++];
            if (code == 0)
                throw new ProtocolException(ProtocolErrorCode.InvalidCobs, read - 1);
            var run = code - 1;
            if (run > encoded.Length - read)
                throw new ProtocolException(ProtocolErrorCode.InvalidCobs, read - 1);
            for (var i = 0; i < run; i++)
            {
                var item = encoded[read++];
                if (item == 0)
                    throw new ProtocolException(ProtocolErrorCode.InvalidCobs, read - 1);
                if (write >= output.Length)
                    throw new ProtocolException(ProtocolErrorCode.LimitExceeded, read - 1);
                output[write++] = item;
            }
            if (code != 0xff && read < encoded.Length)
            {
                if (write >= output.Length)
                    throw new ProtocolException(ProtocolErrorCode.LimitExceeded, read);
                output[write++] = 0;
            }
        }
        return output[..write];
    }

    /// <summary>Encodes a frame into its raw versioned envelope with CRC.</summary>
    /// <param name="frame">Frame to encode.</param><param name="limits">Optional size limits.</param>
    /// <returns>A newly allocated raw frame.</returns>
    /// <exception cref="ProtocolException">The frame is invalid, or flags or size violate the protocol or configured limits.</exception>
    public static byte[] EncodeRawFrame(BoardFrame frame, ProtocolLimits? limits = null)
    {
        if (frame is null) throw new ProtocolException(ProtocolErrorCode.InvalidArgument);
        var effective = limits ?? new ProtocolLimits();
        effective.CheckPayloadLength(frame.PayloadSpan.Length);
        if (frame.Version != 1)
            throw new ProtocolException(ProtocolErrorCode.UnsupportedVersion, detail: frame.Version);
        if ((frame.Flags & 0xf8) != 0)
            throw new ProtocolException(ProtocolErrorCode.ReservedFlags, detail: (uint)(frame.Flags & 0xf8));
        var payloadLength = frame.PayloadSpan.Length;
        var lengthBytes = EncodeUleb((uint)payloadLength);
        var rawLength = checked(5 + lengthBytes.Length + payloadLength + 2);
        // payloadLength is capped before this point. Since the header is at
        // most 5 bytes, ULEB at most 5 bytes, and CRC 2 bytes, rawLength is
        // bounded by MaxRawBytes = payload cap + 12 before allocation.
        var raw = new byte[rawLength];
        raw[0] = frame.Version;
        raw[1] = frame.Flags;
        raw[2] = frame.MessageType;
        BinaryPrimitives.WriteUInt16LittleEndian(raw.AsSpan(3, 2), frame.RequestId);
        lengthBytes.CopyTo(raw, 5);
        frame.PayloadSpan.CopyTo(raw.AsSpan(5 + lengthBytes.Length));
        var crcOffset = rawLength - 2;
        BinaryPrimitives.WriteUInt16LittleEndian(raw.AsSpan(crcOffset, 2), Crc16(raw.AsSpan(0, crcOffset)));
        return raw;
    }

    /// <summary>Encodes a frame as COBS wire bytes with a zero terminator.</summary>
    /// <param name="frame">Frame to encode.</param><param name="limits">Optional size limits.</param>
    /// <returns>A newly allocated delimited wire frame.</returns>
    /// <exception cref="ProtocolException">The frame is invalid or exceeds configured limits.</exception>
    public static byte[] EncodeFrame(BoardFrame frame, ProtocolLimits? limits = null)
    {
        var effective = limits ?? new ProtocolLimits();
        var raw = EncodeRawFrame(frame, effective);
        var encoded = CobsEncode(raw, effective);
        var wire = new byte[encoded.Length + 1];
        encoded.CopyTo(wire, 0);
        wire[^1] = 0;
        return wire;
    }

    /// <summary>Decodes one raw frame, checking its envelope and CRC while leaving payload interpretation opaque.</summary>
    /// <param name="input">Source array.</param><param name="offset">Slice start.</param><param name="length">Slice length.</param><param name="limits">Optional configured limits.</param>
    /// <returns>The frame and raw bytes consumed from the slice.</returns>
    /// <exception cref="ProtocolException">The slice, envelope, CRC, or limits are invalid.</exception>
    public static DecodeResult<BoardFrame> DecodeRawFrame(byte[] input, int offset, int length, ProtocolLimits? limits = null)
    {
        var effective = limits ?? new ProtocolLimits();
        var raw = CheckedSlice(input, offset, length, effective, enforcePayloadCap: false);
        if (raw.Length > effective.MaxRawBytes)
            throw new ProtocolException(ProtocolErrorCode.LimitExceeded);
        if (raw.Length < 8)
            throw new ProtocolException(ProtocolErrorCode.InputTooShort, offset + raw.Length);

        var crcOffset = raw.Length - 2;
        // BVM09 compound-fault rows require checksum validation before the
        // declared payload extent. The physical minimum above is safe to
        // check first; no payload bytes are copied until all structure passes.
        var expected = BinaryPrimitives.ReadUInt16LittleEndian(raw[crcOffset..]);
        if (Crc16(raw[..crcOffset]) != expected)
            throw new ProtocolException(ProtocolErrorCode.BadCrc, offset + crcOffset);

        var version = raw[0];
        var flags = raw[1];
        if (version != 1)
            throw new ProtocolException(ProtocolErrorCode.UnsupportedVersion, offset, version);
        if ((flags & 0xf8) != 0)
            throw new ProtocolException(ProtocolErrorCode.ReservedFlags, offset + 1, (uint)(flags & 0xf8));
        var lengthResult = DecodeUlebFromSpan(raw[5..crcOffset], offset + 5);
        if ((long)lengthResult.BytesConsumed + 5 + lengthResult.Value + 2 != raw.Length)
            throw new ProtocolException(ProtocolErrorCode.PayloadLengthMismatch, offset + 5);
        effective.CheckPayloadLength(checked((int)lengthResult.Value));
        var payloadStart = 5 + lengthResult.BytesConsumed;
        var payload = raw.Slice(payloadStart, checked((int)lengthResult.Value)).ToArray();
        var frame = new BoardFrame(version, flags, raw[2], BinaryPrimitives.ReadUInt16LittleEndian(raw[3..5]), payload, effective);
        return new DecodeResult<BoardFrame>(frame, raw.Length);
    }

    /// <summary>Decodes one zero-terminated COBS wire frame.</summary>
    /// <param name="input">Source array.</param><param name="offset">Slice start.</param><param name="length">Slice length.</param><param name="limits">Optional configured limits.</param>
    /// <returns>The decoded frame and wire bytes consumed from the slice.</returns>
    /// <exception cref="ProtocolException">The delimiter, COBS block, envelope, CRC, or limits are invalid.</exception>
    public static DecodeResult<BoardFrame> DecodeFrame(byte[] input, int offset, int length, ProtocolLimits? limits = null)
    {
        if (input is null)
            throw new ProtocolException(ProtocolErrorCode.InvalidArgument);
        var effective = limits ?? new ProtocolLimits();
        var wire = CheckedSlice(input, offset, length, effective, enforcePayloadCap: false);
        if (wire.Length == 0)
            throw new ProtocolException(ProtocolErrorCode.InputTooShort, offset);
        if (wire.Length > effective.MaxWireBytes)
            throw new ProtocolException(ProtocolErrorCode.LimitExceeded);
        if (wire[^1] != 0)
            throw new ProtocolException(ProtocolErrorCode.MissingTerminator, offset + wire.Length);
        var encoded = wire[..^1];
        var raw = CobsDecode(encoded, effective);
        var decoded = DecodeRawFrame(raw, 0, raw.Length, effective);
        return new DecodeResult<BoardFrame>(decoded.Value, wire.Length);
    }

    internal static ReadOnlySpan<byte> CheckedSlice(byte[] input, int offset, int length, ProtocolLimits limits, bool enforcePayloadCap = true)
    {
        if (input is null)
            throw new ProtocolException(ProtocolErrorCode.InvalidArgument);
        ArgumentNullException.ThrowIfNull(limits);
        if (offset < 0 || length < 0)
            throw new ProtocolException(ProtocolErrorCode.InvalidArgument, Math.Max(offset, 0));
        if (offset > input.Length || length > input.Length - offset)
            throw new ProtocolException(ProtocolErrorCode.InputTooShort, Math.Max(offset, 0));
        if (enforcePayloadCap && length > limits.MaxPayloadBytes)
            throw new ProtocolException(ProtocolErrorCode.LimitExceeded, offset, (uint)length);
        return input.AsSpan(offset, length);
    }

    internal static string DecodeStrictUtf8(ReadOnlySpan<byte> bytes, int offset)
    {
        try
        {
            return StrictUtf8.GetString(bytes);
        }
        catch (DecoderFallbackException)
        {
            throw new ProtocolException(ProtocolErrorCode.InvalidUtf8, offset);
        }
    }

    private static DecodeResult<uint> DecodeUlebFromSpan(ReadOnlySpan<byte> span, int offset)
    {
        uint value = 0;
        for (var index = 0; index < Math.Min(span.Length, 5); index++)
        {
            var next = span[index];
            if (index == 4 && next > 0x0f)
                throw new ProtocolException(ProtocolErrorCode.UlebOverflow, offset + index);
            value |= (uint)(next & 0x7f) << (index * 7);
            if (next < 0x80)
                return new DecodeResult<uint>(value, index + 1);
        }
        // Fifth-byte continuation and width overflow are rejected in-loop.
        throw new ProtocolException(ProtocolErrorCode.TruncatedUleb, offset + span.Length);
    }
}
