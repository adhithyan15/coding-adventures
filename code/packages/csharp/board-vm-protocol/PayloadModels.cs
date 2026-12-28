namespace CodingAdventures.BoardVmProtocol;

/// <summary>HELLO payload fields.</summary>
/// <param name="MinVersion">Minimum protocol version offered.</param><param name="MaxVersion">Maximum protocol version offered.</param><param name="HostName">Host name encoded as UTF-8.</param><param name="HostNonce">Opaque host correlation nonce.</param>
public sealed record HelloPayload(byte MinVersion, byte MaxVersion, string HostName, uint HostNonce);
/// <summary>HELLO_ACK payload fields; version and nonces remain structurally opaque.</summary>
/// <param name="SelectedVersion">Selected version byte.</param><param name="BoardName">Board name.</param><param name="RuntimeName">Runtime name.</param><param name="HostNonce">Echoed host nonce.</param><param name="BoardNonce">Board nonce.</param><param name="MaxFramePayload">Advertised payload ceiling.</param>
public sealed record HelloAckPayload(byte SelectedVersion, string BoardName, string RuntimeName, uint HostNonce, uint BoardNonce, ushort MaxFramePayload);
/// <summary>A capability identifier, version, flags, and UTF-8 name.</summary>
/// <param name="Id">Capability identifier.</param><param name="Version">Capability version.</param><param name="Flags">Opaque capability flags preserved as a 16-bit value.</param><param name="Name">Capability name.</param>
public sealed record CapabilityDescriptor(ushort Id, byte Version, ushort Flags, string Name);
/// <summary>Fixed CAPS_REPORT header, including its declared capability count.</summary>
/// <param name="BoardId">Board identifier.</param><param name="RuntimeId">Runtime identifier.</param><param name="MaxProgramBytes">Maximum program size.</param><param name="MaxStackValues">Maximum stack values.</param><param name="MaxHandles">Maximum open handles.</param><param name="SupportsStoreProgram">Whether program storage is supported.</param><param name="CapabilityCount">Declared following capability count; this header value does not decode entries.</param>
public sealed record CapsReportHeader(string BoardId, string RuntimeId, uint MaxProgramBytes, byte MaxStackValues, byte MaxHandles, bool SupportsStoreProgram, uint CapabilityCount);
/// <summary>PROGRAM_BEGIN upload metadata.</summary>
/// <param name="ProgramId">Program identifier.</param><param name="Format">Opaque format byte; supported values follow BVM01.</param><param name="TotalLength">Declared program byte length.</param><param name="ProgramCrc32">Program CRC-32 value.</param>
public sealed record ProgramBeginPayload(ushort ProgramId, byte Format, uint TotalLength, uint ProgramCrc32);
/// <summary>PROGRAM_CHUNK fields with owned byte storage.</summary>
public sealed class ProgramChunkPayload
{
    private readonly byte[] _bytes;

    /// <summary>Creates a chunk payload and copies the supplied bytes.</summary>
    /// <param name="programId">Program identifier.</param><param name="offset">Byte offset in the program.</param><param name="bytes">Chunk data to copy.</param><param name="limits">Optional configured limits.</param>
    /// <exception cref="ProtocolException">The byte array is null or exceeds configured limits.</exception>
    public ProgramChunkPayload(ushort programId, uint offset, byte[] bytes, ProtocolLimits? limits = null)
        : this(programId, offset, bytes, limits, takeOwnership: false)
    {
    }

    private ProgramChunkPayload(ushort programId, uint offset, byte[] bytes, ProtocolLimits? limits, bool takeOwnership)
    {
        if (bytes is null) throw new ProtocolException(ProtocolErrorCode.InvalidArgument);
        PayloadCodec.CheckProgramChunkBytesLength(bytes.Length, limits);
        ProgramId = programId;
        Offset = offset;
        _bytes = takeOwnership ? bytes : bytes.ToArray();
    }

    internal static ProgramChunkPayload FromOwned(ushort programId, uint offset, byte[] bytes, ProtocolLimits limits) =>
        new(programId, offset, bytes, limits, takeOwnership: true);

    /// <summary>Gets the program identifier.</summary>
    public ushort ProgramId { get; }
    /// <summary>Gets the byte offset in the program.</summary>
    public uint Offset { get; }
    /// <summary>Gets a copy of the chunk bytes.</summary>
    public byte[] Bytes => _bytes.ToArray();
    internal ReadOnlySpan<byte> BytesSpan => _bytes;
}
/// <summary>PROGRAM_END payload containing a program identifier.</summary>
/// <param name="ProgramId">Program identifier.</param>
public sealed record ProgramEndPayload(ushort ProgramId);
/// <summary>RUN request fields.</summary>
/// <param name="ProgramId">Program identifier.</param><param name="Flags">RUN flags; reserved bits are rejected by the codec.</param><param name="InstructionBudget">Instruction budget.</param><param name="TimeBudgetMs">Time budget in milliseconds.</param>
public sealed record RunRequestPayload(ushort ProgramId, byte Flags, uint InstructionBudget, uint TimeBudgetMs);
/// <summary>Fixed RUN_REPORT header; return values are not consumed by this header decoder.</summary>
/// <param name="ProgramId">Program identifier.</param><param name="Status">Status byte.</param><param name="InstructionsExecuted">Instructions executed.</param><param name="ElapsedMs">Elapsed milliseconds.</param><param name="StackDepth">Reported stack depth.</param><param name="OpenHandles">Reported open handles.</param><param name="ReturnCount">Declared return count; this header type does not decode return entries.</param>
public sealed record RunReportHeader(ushort ProgramId, byte Status, uint InstructionsExecuted, uint ElapsedMs, byte StackDepth, byte OpenHandles, uint ReturnCount);
/// <summary>STORE_PROGRAM payload fields.</summary>
/// <param name="ProgramId">Program identifier.</param><param name="Slot">Storage slot.</param><param name="BootPolicy">BVM01 boot policy byte.</param>
public sealed record StoreProgramPayload(ushort ProgramId, byte Slot, byte BootPolicy);
/// <summary>Protocol ERROR payload.</summary>
/// <param name="Code">Error code.</param><param name="RequestId">Correlated request identifier.</param><param name="ProgramId">Program identifier or BVM01 sentinel.</param><param name="BytecodeOffset">Bytecode offset or BVM01 sentinel.</param><param name="Message">Error message.</param>
public sealed record ErrorPayload(ushort Code, ushort RequestId, ushort ProgramId, uint BytecodeOffset, string Message);
/// <summary>PING payload containing a 32-bit nonce.</summary>
/// <param name="Nonce">Nonce value.</param>
public sealed record PingPayload(uint Nonce);
/// <summary>PONG payload containing the echoed 32-bit nonce.</summary>
/// <param name="Nonce">Echoed nonce value.</param>
public sealed record PongPayload(uint Nonce);

/// <summary>Tag identifying a BVM value payload representation.</summary>
public enum ValueKind : byte
{
    /// <summary>Unit value.</summary>
    Unit = 0,
    /// <summary>Boolean value.</summary>
    Bool = 1,
    /// <summary>Unsigned 8-bit value.</summary>
    U8 = 2,
    /// <summary>Unsigned 16-bit value.</summary>
    U16 = 3,
    /// <summary>Unsigned 32-bit value.</summary>
    U32 = 4,
    /// <summary>Signed 16-bit value.</summary>
    I16 = 5,
    /// <summary>Handle identifier.</summary>
    Handle = 6,
    /// <summary>Byte sequence.</summary>
    Bytes = 7,
    /// <summary>UTF-8 string value.</summary>
    String = 8
}

/// <summary>A tagged BVM value; byte and string data are copied or immutable.</summary>
public sealed class BoardValue
{
    private readonly byte[]? _bytes;

    private BoardValue(ValueKind kind, ulong number, bool boolean, short signed, byte[]? bytes, string? text, bool takeOwnership = false)
    {
        Kind = kind;
        Number = number;
        Boolean = boolean;
        Signed = signed;
        _bytes = takeOwnership ? bytes : bytes?.ToArray();
        Text = text;
    }

    /// <summary>Gets the value tag.</summary>
    public ValueKind Kind { get; }
    /// <summary>Gets the unsigned numeric value used by unsigned and handle kinds.</summary>
    public ulong Number { get; }
    /// <summary>Gets the boolean value.</summary>
    public bool Boolean { get; }
    /// <summary>Gets the signed 16-bit value.</summary>
    public short Signed { get; }
    /// <summary>Gets a copy of the byte value, or an empty array for other kinds.</summary>
    public byte[] Bytes => _bytes?.ToArray() ?? [];
    internal ReadOnlySpan<byte> BytesSpan => _bytes;
    /// <summary>Gets the string value, or null for non-string kinds.</summary>
    public string? Text { get; }

    /// <summary>Creates a unit value.</summary>
    public static BoardValue Unit() => new(ValueKind.Unit, 0, false, 0, null, null);
    /// <summary>Creates a boolean value.</summary><param name="value">Boolean payload.</param>
    public static BoardValue Bool(bool value) => new(ValueKind.Bool, 0, value, 0, null, null);
    /// <summary>Creates an unsigned 8-bit value.</summary><param name="value">Numeric payload.</param>
    public static BoardValue U8(byte value) => new(ValueKind.U8, value, false, 0, null, null);
    /// <summary>Creates an unsigned 16-bit value.</summary><param name="value">Numeric payload.</param>
    public static BoardValue U16(ushort value) => new(ValueKind.U16, value, false, 0, null, null);
    /// <summary>Creates an unsigned 32-bit value.</summary><param name="value">Numeric payload.</param>
    public static BoardValue U32(uint value) => new(ValueKind.U32, value, false, 0, null, null);
    /// <summary>Creates a signed 16-bit value.</summary><param name="value">Numeric payload.</param>
    public static BoardValue I16(short value) => new(ValueKind.I16, 0, false, value, null, null);
    /// <summary>Creates a handle value.</summary><param name="value">Handle identifier.</param>
    public static BoardValue Handle(ushort value) => new(ValueKind.Handle, value, false, 0, null, null);
    /// <summary>Creates a byte-string value and copies its input.</summary>
    /// <param name="value">Bytes to copy.</param><param name="limits">Optional configured limits.</param>
    /// <exception cref="ProtocolException">The array is null or the value exceeds configured limits.</exception>
    public static BoardValue ByteArray(byte[] value, ProtocolLimits? limits = null)
    {
        if (value is null) throw new ProtocolException(ProtocolErrorCode.InvalidArgument);
        PayloadCodec.CheckByteValueLength(value.Length, limits);
        return new(ValueKind.Bytes, 0, false, 0, value, null);
    }

    internal static BoardValue FromOwnedBytes(byte[] value, ProtocolLimits limits) =>
        new(ValueKind.Bytes, 0, false, 0, value, null, takeOwnership: true);

    /// <summary>Creates a UTF-8 string value after validating its encoded size.</summary>
    /// <param name="value">String value.</param><param name="limits">Optional configured limits.</param>
    /// <exception cref="ProtocolException">The string is invalid or exceeds configured limits.</exception>
    public static BoardValue String(string value, ProtocolLimits? limits = null)
    {
        PayloadCodec.CheckStringValue(value, limits);
        return new(ValueKind.String, 0, false, 0, null, value);
    }
}
