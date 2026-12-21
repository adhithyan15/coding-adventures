namespace CodingAdventures.BoardVmProtocol;

/// <summary>Configures maximum payload, raw-frame, and wire-frame sizes.</summary>
public sealed record ProtocolLimits
{
    /// <summary>Creates limits bounded by the BVM01 16-bit payload ceiling.</summary>
    /// <param name="maxPayloadBytes">Maximum payload size in bytes.</param>
    /// <exception cref="ProtocolException">The value is outside the supported range.</exception>
    public ProtocolLimits(int maxPayloadBytes = ushort.MaxValue)
    {
        if (maxPayloadBytes < 0 || maxPayloadBytes > ushort.MaxValue)
            throw new ProtocolException(ProtocolErrorCode.OutOfRange);
        MaxPayloadBytes = maxPayloadBytes;
    }

    /// <summary>Gets the configured maximum payload bytes.</summary>
    public int MaxPayloadBytes { get; }
    /// <summary>Gets the maximum raw frame size including envelope and CRC.</summary>
    public int MaxRawBytes => checked(MaxPayloadBytes + 12);
    /// <summary>Gets the maximum COBS wire size including delimiter overhead.</summary>
    public int MaxWireBytes => checked(MaxRawBytes + MaxRawBytes / 254 + 2);

    internal void CheckPayloadLength(int length)
    {
        if (length < 0 || length > MaxPayloadBytes)
            throw new ProtocolException(ProtocolErrorCode.LimitExceeded, detail: (uint)Math.Max(length, 0));
    }
}
