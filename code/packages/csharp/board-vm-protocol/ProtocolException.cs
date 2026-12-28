namespace CodingAdventures.BoardVmProtocol;

/// <summary>Stable categories for BVM protocol decoding and encoding failures.</summary>
public enum ProtocolErrorCode
{
    /// <summary>Input ended before a required field was complete.</summary>
    InputTooShort,
    /// <summary>The wire frame terminator is missing.</summary>
    MissingTerminator,
    /// <summary>The COBS block is malformed.</summary>
    InvalidCobs,
    /// <summary>The ULEB128 value is truncated.</summary>
    TruncatedUleb,
    /// <summary>The ULEB128 value exceeds the u32 range.</summary>
    UlebOverflow,
    /// <summary>The declared payload length does not match the frame extent.</summary>
    PayloadLengthMismatch,
    /// <summary>The frame checksum is invalid.</summary>
    BadCrc,
    /// <summary>The frame version is unsupported.</summary>
    UnsupportedVersion,
    /// <summary>The frame contains reserved flags.</summary>
    ReservedFlags,
    /// <summary>A string field is not valid UTF-8.</summary>
    InvalidUtf8,
    /// <summary>Unexpected bytes remain after a complete payload.</summary>
    TrailingBytes,
    /// <summary>A wire value tag is unsupported.</summary>
    UnsupportedValue,
    /// <summary>A boolean wire value is not 0 or 1.</summary>
    InvalidBool,
    /// <summary>A public argument or slice is invalid.</summary>
    InvalidArgument,
    /// <summary>A configured size limit was exceeded.</summary>
    LimitExceeded,
    /// <summary>A public scalar is outside its wire range.</summary>
    OutOfRange
}

/// <summary>Typed protocol failure with a stable code and bounded numeric context.</summary>
public sealed class ProtocolException : Exception
{
    internal ProtocolException(ProtocolErrorCode code, int offset = -1, uint detail = 0)
        : base(FormatMessage(code, detail))
    {
        Code = code;
        Offset = offset;
        Detail = detail;
    }

    /// <summary>Gets the stable protocol error category.</summary>
    public ProtocolErrorCode Code { get; }
    /// <summary>Gets the relevant input offset, or -1 when not applicable.</summary>
    public int Offset { get; }
    /// <summary>Gets numeric error detail, such as an offending wire value.</summary>
    public uint Detail { get; }

    /// <summary>Gets the stable category name for this error code.</summary>
    public string Category => Code switch
    {
        ProtocolErrorCode.InputTooShort => "input_too_short",
        ProtocolErrorCode.MissingTerminator => "missing_terminator",
        ProtocolErrorCode.InvalidCobs => "invalid_cobs",
        ProtocolErrorCode.TruncatedUleb => "truncated_uleb",
        ProtocolErrorCode.UlebOverflow => "uleb_overflow",
        ProtocolErrorCode.PayloadLengthMismatch => "payload_length_mismatch",
        ProtocolErrorCode.BadCrc => "bad_crc",
        ProtocolErrorCode.UnsupportedVersion => $"unsupported_version:{Detail}",
        ProtocolErrorCode.ReservedFlags => $"reserved_flags:{Detail}",
        ProtocolErrorCode.InvalidUtf8 => "invalid_utf8",
        ProtocolErrorCode.TrailingBytes => "trailing_bytes",
        ProtocolErrorCode.UnsupportedValue => $"unsupported_value:{Detail}",
        ProtocolErrorCode.InvalidBool => $"invalid_bool:{Detail}",
        ProtocolErrorCode.InvalidArgument => "invalid_argument",
        ProtocolErrorCode.LimitExceeded => "limit_exceeded",
        ProtocolErrorCode.OutOfRange => "out_of_range",
        _ => "invalid_argument"
    };

    private static string FormatMessage(ProtocolErrorCode code, uint detail) => code switch
    {
        ProtocolErrorCode.UnsupportedVersion => $"unsupported_version:{detail}",
        ProtocolErrorCode.ReservedFlags => $"reserved_flags:{detail}",
        ProtocolErrorCode.UnsupportedValue => $"unsupported_value:{detail}",
        ProtocolErrorCode.InvalidBool => $"invalid_bool:{detail}",
        _ => code.ToString()
    };
}
