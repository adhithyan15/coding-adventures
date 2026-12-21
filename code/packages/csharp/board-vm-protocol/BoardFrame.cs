namespace CodingAdventures.BoardVmProtocol;

/// <summary>An immutable protocol frame with an owned payload copy.</summary>
public sealed class BoardFrame
{
    private readonly byte[] _payload;

    /// <summary>Creates a frame and copies its payload.</summary>
    /// <param name="version">Wire protocol version.</param><param name="flags">Frame flag byte.</param><param name="messageType">Opaque message type tag.</param><param name="requestId">Request correlation identifier.</param><param name="payload">Payload bytes to copy.</param><param name="limits">Optional payload limits; defaults to <see cref="ProtocolLimits"/>.</param>
    /// <exception cref="ProtocolException">The payload is null or exceeds the configured limit.</exception>
    public BoardFrame(byte version, byte flags, byte messageType, ushort requestId, byte[] payload, ProtocolLimits? limits = null)
    {
        if (payload is null) throw new ProtocolException(ProtocolErrorCode.InvalidArgument);
        var effective = limits ?? new ProtocolLimits();
        effective.CheckPayloadLength(payload.Length);
        Version = version;
        Flags = flags;
        MessageType = messageType;
        RequestId = requestId;
        _payload = payload.ToArray();
    }

    /// <summary>Gets the frame version byte.</summary>
    public byte Version { get; }
    /// <summary>Gets the frame flags without applying session-level interpretation.</summary>
    public byte Flags { get; }
    /// <summary>Gets the opaque message type tag.</summary>
    public byte MessageType { get; }
    /// <summary>Gets the request identifier.</summary>
    public ushort RequestId { get; }
    /// <summary>Gets a copy of the payload; changes to it do not affect this frame.</summary>
    public byte[] Payload => _payload.ToArray();
    internal ReadOnlySpan<byte> PayloadSpan => _payload;
}

/// <summary>A decoded value and the number of bytes consumed from the supplied slice.</summary>
/// <typeparam name="T">Decoded value type.</typeparam>
/// <param name="Value">Decoded value.</param>
/// <param name="BytesConsumed">Bytes consumed from the slice start.</param>
public sealed record DecodeResult<T>(T Value, int BytesConsumed);
