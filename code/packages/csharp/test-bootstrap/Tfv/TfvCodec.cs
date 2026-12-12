using System.Globalization;
using System.Numerics;
using System.Text;

namespace CodingAdventures.TestBootstrap.Tfv;

/// <summary>
/// The eight value kinds carried by TFV v1 (TF01 section 2.2).
/// </summary>
public enum TfvKind
{
    /// <summary><c>N</c> — null.</summary>
    Null,

    /// <summary><c>T</c> / <c>F</c> — boolean.</summary>
    Bool,

    /// <summary><c>I&lt;int&gt;</c> — arbitrary-precision integer up to 1,000 digits.</summary>
    Int,

    /// <summary><c>D&lt;16 hex&gt;</c> — exact IEEE-754 float64 bit pattern.</summary>
    F64,

    /// <summary><c>X&lt;hex&gt;</c> — raw byte sequence.</summary>
    Bytes,

    /// <summary><c>S&lt;hex&gt;</c> — strict UTF-8 text.</summary>
    Text,

    /// <summary><c>L&lt;n&gt; ...</c> — ordered sequence of values.</summary>
    List,

    /// <summary><c>M&lt;n&gt; ...</c> — unordered key/value map with deep-unique keys.</summary>
    Map,
}

/// <summary>
/// An immutable value in the TFV v1 typed AST (TF01 section 2.2).
/// </summary>
/// <remarks>
/// <para>
/// Every TFV value carries its exact protocol representation rather than collapsing into
/// host CLR types. In particular:
/// </para>
/// <list type="bullet">
/// <item><see cref="TfvKind.Int"/> keeps arbitrary-precision integers up to 1,000 decimal
/// digits via <see cref="BigInteger"/> (and never <c>I-0</c> or leading zeros);</item>
/// <item><see cref="TfvKind.F64"/> keeps the raw 64-bit IEEE-754 bit pattern via
/// <see cref="BitConverter.DoubleToInt64Bits"/>, preserving <c>-0.0</c> and every NaN
/// payload;</item>
/// <item><see cref="TfvKind.Bytes"/> and <see cref="TfvKind.Text"/> remain distinct kinds
/// so <c>X61</c> never equals <c>S61</c>;</item>
/// <item><see cref="TfvKind.Map"/> enforces key uniqueness under
/// <see cref="TfvCodec.ValuesEqual"/>.</item>
/// </list>
/// </remarks>
public sealed class TfvValue
{
    private static readonly UTF8Encoding StrictUtf8 = new(encoderShouldEmitUTF8Identifier: false, throwOnInvalidBytes: true);

    private readonly bool boolVal;
    private readonly BigInteger intVal;
    private readonly string? intText;
    private readonly ulong f64Bits;
    private readonly byte[]? bytesVal;
    private readonly string? textVal;
    private readonly TfvValue[]? listVal;
    private readonly KeyValuePair<TfvValue, TfvValue>[]? mapVal;

    private TfvValue(
        TfvKind kind,
        bool boolVal = false,
        BigInteger intVal = default,
        string? intText = null,
        ulong f64Bits = 0,
        byte[]? bytesVal = null,
        string? textVal = null,
        TfvValue[]? listVal = null,
        KeyValuePair<TfvValue, TfvValue>[]? mapVal = null)
    {
        Kind = kind;
        this.boolVal = boolVal;
        this.intVal = intVal;
        this.intText = intText;
        this.f64Bits = f64Bits;
        this.bytesVal = bytesVal;
        this.textVal = textVal;
        this.listVal = listVal;
        this.mapVal = mapVal;
    }

    /// <summary>The TFV kind tag of this value.</summary>
    public TfvKind Kind { get; }

    /// <summary>The singleton null value (<c>N</c>).</summary>
    public static TfvValue Null { get; } = new(TfvKind.Null);

    /// <summary>The singleton boolean true value (<c>T</c>).</summary>
    public static TfvValue True { get; } = new(TfvKind.Bool, boolVal: true);

    /// <summary>The singleton boolean false value (<c>F</c>).</summary>
    public static TfvValue False { get; } = new(TfvKind.Bool, boolVal: false);

    /// <summary>Creates a boolean value (<c>T</c> or <c>F</c>).</summary>
    public static TfvValue FromBool(bool value) => value ? True : False;

    /// <summary>
    /// Creates an integer value (<c>I&lt;int&gt;</c>), rejecting integers exceeding
    /// <see cref="TfvValidator.MaxIntDigits"/> (1,000) decimal digits.
    /// </summary>
    public static TfvValue FromInt(BigInteger value)
    {
        string text = value.ToString(CultureInfo.InvariantCulture);
        int digits = text.StartsWith('-') ? text.Length - 1 : text.Length;
        if (digits > TfvValidator.MaxIntDigits)
        {
            throw new ArgumentOutOfRangeException(
                nameof(value),
                $"integer of {digits} digits exceeds {TfvValidator.MaxIntDigits}");
        }

        return new TfvValue(TfvKind.Int, intVal: value, intText: text);
    }

    /// <summary>Creates an integer value from a signed 64-bit integer.</summary>
    public static TfvValue FromInt64(long value) => FromInt(new BigInteger(value));

    /// <summary>Creates an integer value from an unsigned 64-bit integer.</summary>
    public static TfvValue FromUInt64(ulong value) => FromInt(new BigInteger(value));

    internal static TfvValue FromCanonicalIntText(string text)
    {
        BigInteger parsed = BigInteger.Parse(text, CultureInfo.InvariantCulture);
        return new TfvValue(TfvKind.Int, intVal: parsed, intText: text);
    }

    /// <summary>Creates an IEEE-754 float64 value from its exact 64-bit pattern.</summary>
    public static TfvValue FromF64Bits(ulong bits) => new(TfvKind.F64, f64Bits: bits);

    /// <summary>
    /// Creates an IEEE-754 float64 value from <paramref name="value"/> using
    /// <see cref="BitConverter.DoubleToInt64Bits"/>.
    /// </summary>
    public static TfvValue FromDouble(double value) =>
        new(TfvKind.F64, f64Bits: unchecked((ulong)BitConverter.DoubleToInt64Bits(value)));

    /// <summary>Creates a byte-string value (<c>X&lt;hex&gt;</c>), defensively copying the bytes.</summary>
    public static TfvValue FromBytes(ReadOnlySpan<byte> bytes) =>
        new(TfvKind.Bytes, bytesVal: bytes.ToArray());

    /// <summary>Creates a byte-string value (<c>X&lt;hex&gt;</c>), defensively copying <paramref name="bytes"/>.</summary>
    public static TfvValue FromBytes(byte[] bytes)
    {
        ArgumentNullException.ThrowIfNull(bytes);
        return FromBytes(bytes.AsSpan());
    }

    /// <summary>
    /// Creates a strict UTF-8 text value (<c>S&lt;hex&gt;</c>), rejecting lone UTF-16 surrogates.
    /// </summary>
    public static TfvValue FromText(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        try
        {
            StrictUtf8.GetByteCount(text);
        }
        catch (EncoderFallbackException e)
        {
            throw new ArgumentException("text is not valid UTF-8 (contains lone surrogate)", nameof(text), e);
        }

        return new TfvValue(TfvKind.Text, textVal: text);
    }

    /// <summary>Creates an ordered list value (<c>L&lt;n&gt; ...</c>).</summary>
    public static TfvValue FromList(IEnumerable<TfvValue> items)
    {
        ArgumentNullException.ThrowIfNull(items);
        List<TfvValue> copy = new();
        foreach (TfvValue item in items)
        {
            if (item == null)
            {
                throw new ArgumentException("list items cannot contain null", nameof(items));
            }

            copy.Add(item);
        }

        return new TfvValue(TfvKind.List, listVal: copy.ToArray());
    }

    /// <summary>
    /// Creates a map value (<c>M&lt;n&gt; ...</c>), preserving entry order and rejecting
    /// duplicate keys under <see cref="TfvCodec.ValuesEqual"/>.
    /// </summary>
    public static TfvValue FromMap(IEnumerable<KeyValuePair<TfvValue, TfvValue>> entries)
    {
        ArgumentNullException.ThrowIfNull(entries);
        List<KeyValuePair<TfvValue, TfvValue>> copy = new();
        HashSet<TfvValue> seenKeys = new(TfvValueComparer.Instance);
        foreach (KeyValuePair<TfvValue, TfvValue> entry in entries)
        {
            if (entry.Key == null || entry.Value == null)
            {
                throw new ArgumentException("map keys and values cannot be null", nameof(entries));
            }

            if (!seenKeys.Add(entry.Key))
            {
                throw new ArgumentException("map has two deep-equal keys", nameof(entries));
            }

            copy.Add(entry);
        }

        return new TfvValue(TfvKind.Map, mapVal: copy.ToArray());
    }

    /// <summary>The boolean value when <see cref="Kind"/> is <see cref="TfvKind.Bool"/>, else <c>null</c>.</summary>
    public bool? AsBool() => Kind == TfvKind.Bool ? boolVal : null;

    /// <summary>The integer value when <see cref="Kind"/> is <see cref="TfvKind.Int"/>, else <c>null</c>.</summary>
    public BigInteger? AsBigInteger() => Kind == TfvKind.Int ? intVal : null;

    /// <summary>The canonical integer text when <see cref="Kind"/> is <see cref="TfvKind.Int"/>, else <c>null</c>.</summary>
    public string? AsIntText() => Kind == TfvKind.Int ? intText : null;

    /// <summary>The integer as a <c>ulong</c> if <see cref="Kind"/> is <see cref="TfvKind.Int"/> and in range, else <c>null</c>.</summary>
    public ulong? AsUInt64() =>
        Kind == TfvKind.Int && intVal.Sign >= 0 && intVal <= ulong.MaxValue
            ? (ulong)intVal
            : null;

    /// <summary>The raw IEEE-754 64-bit pattern when <see cref="Kind"/> is <see cref="TfvKind.F64"/>, else <c>null</c>.</summary>
    public ulong? AsF64Bits() => Kind == TfvKind.F64 ? f64Bits : null;

    /// <summary>The <c>double</c> when <see cref="Kind"/> is <see cref="TfvKind.F64"/>, else <c>null</c>.</summary>
    public double? AsDouble() =>
        Kind == TfvKind.F64
            ? BitConverter.Int64BitsToDouble(unchecked((long)f64Bits))
            : null;

    /// <summary>A fresh copy of the bytes when <see cref="Kind"/> is <see cref="TfvKind.Bytes"/>, else <c>null</c>.</summary>
    public byte[]? AsBytes() => Kind == TfvKind.Bytes ? (byte[])bytesVal!.Clone() : null;

    internal byte[] UnsafeBytes() => bytesVal!;

    /// <summary>The UTF-8 text when <see cref="Kind"/> is <see cref="TfvKind.Text"/>, else <c>null</c>.</summary>
    public string? AsText() => Kind == TfvKind.Text ? textVal : null;

    /// <summary>The ordered items when <see cref="Kind"/> is <see cref="TfvKind.List"/>, else <c>null</c>.</summary>
    public IReadOnlyList<TfvValue>? AsList() => Kind == TfvKind.List ? listVal : null;

    /// <summary>The ordered key/value entries when <see cref="Kind"/> is <see cref="TfvKind.Map"/>, else <c>null</c>.</summary>
    public IReadOnlyList<KeyValuePair<TfvValue, TfvValue>>? AsMap() => Kind == TfvKind.Map ? mapVal : null;

    /// <summary>Canonical TFV token representation (e.g., <c>L2 I1 S61</c>).</summary>
    public string Encode() => TfvCodec.Encode(this);

    /// <summary>True when this value and <paramref name="other"/> are deep-equal under TF01 section 3.1.</summary>
    public bool DeepEquals(TfvValue? other) => other != null && TfvCodec.ValuesEqual(this, other);

    /// <inheritdoc />
    public override string ToString() => Encode();
}

/// <summary>
/// One record line in a TFV v1 file: an identifier and its ordered named fields.
/// </summary>
public sealed class TfvRecord
{
    /// <summary>Creates a TFV record.</summary>
    public TfvRecord(string id, IReadOnlyList<KeyValuePair<string, TfvValue>> fields)
    {
        ArgumentNullException.ThrowIfNull(id);
        ArgumentNullException.ThrowIfNull(fields);
        Id = id;
        Fields = fields;
    }

    /// <summary>The record identifier matching <c>[A-Za-z0-9._/-]+</c>.</summary>
    public string Id { get; }

    /// <summary>Fields in their written order.</summary>
    public IReadOnlyList<KeyValuePair<string, TfvValue>> Fields { get; }

    /// <summary>Returns the value of <paramref name="name"/>, or <c>null</c> if absent.</summary>
    public TfvValue? Field(string name)
    {
        ArgumentNullException.ThrowIfNull(name);
        foreach (KeyValuePair<string, TfvValue> entry in Fields)
        {
            if (string.Equals(entry.Key, name, StringComparison.Ordinal))
            {
                return entry.Value;
            }
        }

        return null;
    }

    /// <summary>Encodes this record back to its canonical single-line TFV form.</summary>
    public string Encode() => TfvCodec.EncodeRecord(this);
}

internal sealed class TfvValueComparer : IEqualityComparer<TfvValue>
{
    internal static readonly TfvValueComparer Instance = new();

    public bool Equals(TfvValue? x, TfvValue? y)
    {
        if (ReferenceEquals(x, y))
        {
            return true;
        }

        if (x == null || y == null)
        {
            return false;
        }

        return TfvCodec.ValuesEqual(x, y);
    }

    public int GetHashCode(TfvValue obj)
    {
        switch (obj.Kind)
        {
            case TfvKind.Null:
                return 0;
            case TfvKind.Bool:
                return obj.AsBool()!.Value ? 1 : 2;
            case TfvKind.Int:
                return HashCode.Combine(TfvKind.Int, obj.AsIntText());
            case TfvKind.F64:
                return HashCode.Combine(TfvKind.F64, TfvCodec.CanonicalF64Bits(obj.AsF64Bits()!.Value));
            case TfvKind.Bytes:
                {
                    HashCode hc = new();
                    hc.Add(TfvKind.Bytes);
                    byte[] bytes = obj.UnsafeBytes();
                    hc.Add(bytes.Length);
                    foreach (byte b in bytes)
                    {
                        hc.Add(b);
                    }

                    return hc.ToHashCode();
                }

            case TfvKind.Text:
                return HashCode.Combine(TfvKind.Text, obj.AsText());
            case TfvKind.List:
                {
                    HashCode hc = new();
                    hc.Add(TfvKind.List);
                    IReadOnlyList<TfvValue> items = obj.AsList()!;
                    hc.Add(items.Count);
                    foreach (TfvValue item in items)
                    {
                        hc.Add(GetHashCode(item));
                    }

                    return hc.ToHashCode();
                }

            case TfvKind.Map:
                {
                    // Addition modulo 2^32 is associative and commutative, so map entry
                    // order never changes the hash code.
                    IReadOnlyList<KeyValuePair<TfvValue, TfvValue>> entries = obj.AsMap()!;
                    int acc = entries.Count * 397;
                    foreach (KeyValuePair<TfvValue, TfvValue> entry in entries)
                    {
                        unchecked
                        {
                            acc += HashCode.Combine(GetHashCode(entry.Key), GetHashCode(entry.Value));
                        }
                    }

                    return HashCode.Combine(TfvKind.Map, acc);
                }

            default:
                return 0;
        }
    }
}

/// <summary>
/// Strict TFV v1 parser, canonical encoder, and deep-equality engine (TF01 sections 2, 3.1, 8.1).
/// </summary>
public static class TfvCodec
{
    /// <summary>The quiet NaN bit pattern that every NaN canonicalizes to during equality.</summary>
    public const ulong CanonicalNanBits = 0x7ff8_0000_0000_0000UL;

    private static readonly UTF8Encoding StrictUtf8 = new(encoderShouldEmitUTF8Identifier: false, throwOnInvalidBytes: true);

    private static readonly char[] HexDigits = "0123456789abcdef".ToCharArray();

    /// <summary>
    /// Canonicalizes IEEE-754 float64 bit patterns so every NaN collapses to
    /// <see cref="CanonicalNanBits"/> while <c>-0.0</c> and <c>+0.0</c> remain distinct.
    /// </summary>
    /// <remarks>
    /// <code>
    ///   0x7ff8000000000000  quiet NaN      -> 0x7ff8000000000000
    ///   0x7ff0000000000001  signalling NaN -> 0x7ff8000000000000
    ///   0x7ff0000000000000  +infinity      -> 0x7ff0000000000000 (mantissa is 0)
    ///   0x8000000000000000  -0.0           -> 0x8000000000000000 (!= +0.0)
    /// </code>
    /// </remarks>
    public static ulong CanonicalF64Bits(ulong bits)
    {
        ulong exponent = (bits >> 52) & 0x7ffUL;
        ulong mantissa = bits & ((1UL << 52) - 1);
        return exponent == 0x7ffUL && mantissa != 0 ? CanonicalNanBits : bits;
    }

    /// <summary>
    /// Pure deep equality across all eight TFV value kinds (TF01 section 3.1). Never throws.
    /// </summary>
    public static bool ValuesEqual(TfvValue actual, TfvValue expected)
    {
        ArgumentNullException.ThrowIfNull(actual);
        ArgumentNullException.ThrowIfNull(expected);

        if (actual.Kind != expected.Kind)
        {
            return false;
        }

        switch (actual.Kind)
        {
            case TfvKind.Null:
                return true;
            case TfvKind.Bool:
                return actual.AsBool() == expected.AsBool();
            case TfvKind.Int:
                return string.Equals(actual.AsIntText(), expected.AsIntText(), StringComparison.Ordinal);
            case TfvKind.F64:
                return CanonicalF64Bits(actual.AsF64Bits()!.Value) == CanonicalF64Bits(expected.AsF64Bits()!.Value);
            case TfvKind.Bytes:
                return actual.UnsafeBytes().AsSpan().SequenceEqual(expected.UnsafeBytes());
            case TfvKind.Text:
                return string.Equals(actual.AsText(), expected.AsText(), StringComparison.Ordinal);
            case TfvKind.List:
                {
                    IReadOnlyList<TfvValue> xs = actual.AsList()!;
                    IReadOnlyList<TfvValue> ys = expected.AsList()!;
                    if (xs.Count != ys.Count)
                    {
                        return false;
                    }

                    for (int i = 0; i < xs.Count; i++)
                    {
                        if (!ValuesEqual(xs[i], ys[i]))
                        {
                            return false;
                        }
                    }

                    return true;
                }

            case TfvKind.Map:
                {
                    IReadOnlyList<KeyValuePair<TfvValue, TfvValue>> xs = actual.AsMap()!;
                    IReadOnlyList<KeyValuePair<TfvValue, TfvValue>> ys = expected.AsMap()!;
                    if (xs.Count != ys.Count)
                    {
                        return false;
                    }

                    if (xs.Count <= 8)
                    {
                        foreach (KeyValuePair<TfvValue, TfvValue> entry in xs)
                        {
                            bool found = false;
                            foreach (KeyValuePair<TfvValue, TfvValue> other in ys)
                            {
                                if (ValuesEqual(entry.Key, other.Key))
                                {
                                    if (!ValuesEqual(entry.Value, other.Value))
                                    {
                                        return false;
                                    }

                                    found = true;
                                    break;
                                }
                            }

                            if (!found)
                            {
                                return false;
                            }
                        }

                        return true;
                    }

                    Dictionary<TfvValue, TfvValue> lookup = new(ys.Count, TfvValueComparer.Instance);
                    foreach (KeyValuePair<TfvValue, TfvValue> other in ys)
                    {
                        lookup[other.Key] = other.Value;
                    }

                    foreach (KeyValuePair<TfvValue, TfvValue> entry in xs)
                    {
                        if (!lookup.TryGetValue(entry.Key, out TfvValue? otherValue) || !ValuesEqual(entry.Value, otherValue))
                        {
                            return false;
                        }
                    }

                    return true;
                }

            default:
                return false;
        }
    }

    /// <summary>Encodes a single <see cref="TfvValue"/> into canonical TFV token notation.</summary>
    public static string Encode(TfvValue value)
    {
        ArgumentNullException.ThrowIfNull(value);
        StringBuilder sb = new();
        EncodeInto(value, sb);
        return sb.ToString();
    }

    /// <summary>Encodes a <see cref="TfvRecord"/> into its canonical single-line TFV string.</summary>
    public static string EncodeRecord(TfvRecord record)
    {
        ArgumentNullException.ThrowIfNull(record);
        StringBuilder sb = new();
        sb.Append(record.Id)
            .Append(" R")
            .Append(record.Fields.Count.ToString(CultureInfo.InvariantCulture));
        foreach (KeyValuePair<string, TfvValue> field in record.Fields)
        {
            sb.Append(" K").Append(field.Key).Append(' ');
            EncodeInto(field.Value, sb);
        }

        return sb.ToString();
    }

    /// <summary>Encodes a sequence of <see cref="TfvRecord"/>s into a complete TFV v1 document.</summary>
    public static string EncodeFile(IEnumerable<TfvRecord> records)
    {
        ArgumentNullException.ThrowIfNull(records);
        StringBuilder sb = new();
        sb.Append(TfvValidator.Header).Append('\n');
        foreach (TfvRecord record in records)
        {
            sb.Append(EncodeRecord(record)).Append('\n');
        }

        return sb.ToString();
    }

    private static void EncodeInto(TfvValue value, StringBuilder sb)
    {
        switch (value.Kind)
        {
            case TfvKind.Null:
                sb.Append('N');
                break;
            case TfvKind.Bool:
                sb.Append(value.AsBool()!.Value ? 'T' : 'F');
                break;
            case TfvKind.Int:
                sb.Append('I').Append(value.AsIntText());
                break;
            case TfvKind.F64:
                sb.Append('D').Append(value.AsF64Bits()!.Value.ToString("x16", CultureInfo.InvariantCulture));
                break;
            case TfvKind.Bytes:
                sb.Append('X');
                AppendLowerHex(sb, value.UnsafeBytes());
                break;
            case TfvKind.Text:
                sb.Append('S');
                AppendLowerHex(sb, StrictUtf8.GetBytes(value.AsText()!));
                break;
            case TfvKind.List:
                {
                    IReadOnlyList<TfvValue> items = value.AsList()!;
                    sb.Append('L').Append(items.Count.ToString(CultureInfo.InvariantCulture));
                    foreach (TfvValue item in items)
                    {
                        sb.Append(' ');
                        EncodeInto(item, sb);
                    }

                    break;
                }

            case TfvKind.Map:
                {
                    IReadOnlyList<KeyValuePair<TfvValue, TfvValue>> entries = value.AsMap()!;
                    sb.Append('M').Append(entries.Count.ToString(CultureInfo.InvariantCulture));
                    foreach (KeyValuePair<TfvValue, TfvValue> entry in entries)
                    {
                        sb.Append(' ');
                        EncodeInto(entry.Key, sb);
                        sb.Append(' ');
                        EncodeInto(entry.Value, sb);
                    }

                    break;
                }
        }
    }

    private static void AppendLowerHex(StringBuilder sb, byte[] bytes)
    {
        foreach (byte b in bytes)
        {
            sb.Append(HexDigits[b >> 4]).Append(HexDigits[b & 0x0f]);
        }
    }

    /// <summary>
    /// Strictly parses a TFV v1 document into typed <see cref="TfvRecord"/>s, throwing
    /// <see cref="InvalidTfvException"/> on any violation of TF01 section 2 or 8.1.
    /// </summary>
    /// <remarks>
    /// Never pre-allocates container capacity from counts in the input text, checks record-id
    /// uniqueness in O(1) via a <see cref="HashSet{T}"/>, and enforces the 64-level nesting cap
    /// and 1,000-digit integer cap.
    /// </remarks>
    public static IReadOnlyList<TfvRecord> ParseFile(string text)
    {
        ArgumentNullException.ThrowIfNull(text);

        try
        {
            // Reject lone UTF-16 surrogates early.
            StrictUtf8.GetByteCount(text);
        }
        catch (EncoderFallbackException)
        {
            throw new InvalidTfvException("document is not valid UTF-8");
        }

        string[] lines = text.Split('\n');
        int count = lines.Length;
        if (lines[count - 1].Length == 0)
        {
            count--; // optional final trailing LF
        }

        if (count == 0 || lines[0] != TfvValidator.Header)
        {
            throw new InvalidTfvException("the first line must be exactly " + Q(TfvValidator.Header));
        }

        List<TfvRecord> records = new();
        HashSet<string> seenIds = new(StringComparer.Ordinal);
        for (int n = 1; n < count; n++)
        {
            string line = lines[n];
            if (line.Length == 0 || line[0] == '#')
            {
                continue; // blank and comment lines are skipped whole
            }

            TfvRecord record;
            try
            {
                record = ParseRecord(line);
            }
            catch (InvalidTfvException e)
            {
                throw new InvalidTfvException("line " + (n + 1) + ": " + e.Detail);
            }

            if (!seenIds.Add(record.Id))
            {
                throw new InvalidTfvException("line " + (n + 1) + ": duplicate record id " + Q(record.Id));
            }

            records.Add(record);
        }

        return records;
    }

    private static TfvRecord ParseRecord(string line)
    {
        if (line.Contains('\r'))
        {
            throw new InvalidTfvException("carriage return in a record line");
        }

        string[] tokens = line.Split(' ');
        foreach (string t in tokens)
        {
            if (t.Length == 0)
            {
                throw new InvalidTfvException("leading, trailing or doubled space");
            }
        }

        if (tokens.Length < 2)
        {
            throw new InvalidTfvException("a record needs an id and R<n>");
        }

        string id = tokens[0];
        if (!IsValidId(id))
        {
            throw new InvalidTfvException("bad record id " + Q(id));
        }

        if (tokens[1][0] != 'R')
        {
            throw new InvalidTfvException("expected R<n>, got " + Q(tokens[1]));
        }

        int fieldCount = CanonicalNat(tokens[1].Substring(1));
        Reader reader = new(tokens, 2);
        HashSet<string> seenFields = new(StringComparer.Ordinal);
        List<KeyValuePair<string, TfvValue>> fields = new();
        for (int i = 0; i < fieldCount; i++)
        {
            string keyToken = reader.Next();
            string fieldName = keyToken.Substring(1);
            if (keyToken[0] != 'K' || !IsValidFieldName(fieldName))
            {
                throw new InvalidTfvException("bad field key " + Q(keyToken));
            }

            if (!seenFields.Add(fieldName))
            {
                throw new InvalidTfvException("duplicate field " + Q(fieldName));
            }

            TfvValue value = reader.ReadValue(0);
            fields.Add(new KeyValuePair<string, TfvValue>(fieldName, value));
        }

        if (reader.Pos != tokens.Length)
        {
            throw new InvalidTfvException("trailing tokens after the last field");
        }

        return new TfvRecord(id, fields);
    }

    private sealed class Reader
    {
        private readonly string[] tokens;

        internal Reader(string[] tokens, int start)
        {
            this.tokens = tokens;
            Pos = start;
        }

        internal int Pos { get; private set; }

        internal string Next()
        {
            if (Pos >= tokens.Length)
            {
                throw new InvalidTfvException("record ends early");
            }

            return tokens[Pos++];
        }

        internal TfvValue ReadValue(int depth)
        {
            string tok = Next();
            char tag = tok[0];
            string body = tok.Substring(1);
            switch (tag)
            {
                case 'N':
                    if (body.Length != 0)
                    {
                        throw new InvalidTfvException("unexpected body in " + Q(tok));
                    }

                    return TfvValue.Null;

                case 'T':
                    if (body.Length != 0)
                    {
                        throw new InvalidTfvException("unexpected body in " + Q(tok));
                    }

                    return TfvValue.True;

                case 'F':
                    if (body.Length != 0)
                    {
                        throw new InvalidTfvException("unexpected body in " + Q(tok));
                    }

                    return TfvValue.False;

                case 'I':
                    ValidateInt(body);
                    return TfvValue.FromCanonicalIntText(body);

                case 'D':
                    {
                        byte[]? raw = LowerHexBytes(body);
                        if (body.Length != 16 || raw == null)
                        {
                            throw new InvalidTfvException("float needs exactly 16 lowercase hex digits: " + Q(tok));
                        }

                        ulong bits = ulong.Parse(body, NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture);
                        return TfvValue.FromF64Bits(bits);
                    }

                case 'X':
                    {
                        byte[]? raw = LowerHexBytes(body);
                        if (raw == null)
                        {
                            throw new InvalidTfvException("bytes need even-length lowercase hex: " + Q(tok));
                        }

                        return TfvValue.FromBytes(raw.AsSpan());
                    }

                case 'S':
                    {
                        byte[]? raw = LowerHexBytes(body);
                        if (raw == null)
                        {
                            throw new InvalidTfvException("text needs even-length lowercase hex: " + Q(tok));
                        }

                        try
                        {
                            string decoded = StrictUtf8.GetString(raw);
                            return TfvValue.FromText(decoded);
                        }
                        catch (DecoderFallbackException)
                        {
                            throw new InvalidTfvException("text is not strict UTF-8: " + Q(tok));
                        }
                    }

                case 'L':
                case 'M':
                    return ReadContainer(tag, body, depth);

                default:
                    throw new InvalidTfvException("unknown tag in " + Q(tok));
            }
        }

        private TfvValue ReadContainer(char tag, string body, int depth)
        {
            if (depth + 1 > TfvValidator.MaxDepth)
            {
                throw new InvalidTfvException("nesting deeper than " + TfvValidator.MaxDepth);
            }

            int count = CanonicalNat(body);
            if (tag == 'L')
            {
                // Deliberately avoid new List<TfvValue>(count) so an inflated count
                // cannot allocate memory before tokens are read.
                List<TfvValue> items = new();
                for (int i = 0; i < count; i++)
                {
                    items.Add(ReadValue(depth + 1));
                }

                return TfvValue.FromList(items);
            }

            List<KeyValuePair<TfvValue, TfvValue>> entries = new();
            HashSet<TfvValue> seenKeys = new(TfvValueComparer.Instance);
            for (int i = 0; i < count; i++)
            {
                TfvValue key = ReadValue(depth + 1);
                TfvValue val = ReadValue(depth + 1);
                if (!seenKeys.Add(key))
                {
                    throw new InvalidTfvException("duplicate map key");
                }

                entries.Add(new KeyValuePair<TfvValue, TfvValue>(key, val));
            }

            return TfvValue.FromMap(entries);
        }
    }

    internal static string Q(string s)
    {
        const int limit = 64;
        string shown = s.Length > limit ? s.Substring(0, limit) + "..." : s;
        StringBuilder b = new("\"");
        foreach (char c in shown)
        {
            if (c == '\\' || c == '"')
            {
                b.Append('\\').Append(c);
            }
            else if (CorpusJson.Canon.IsNonPrinting(c))
            {
                b.Append("\\u").Append(((int)c).ToString("x4", CultureInfo.InvariantCulture));
            }
            else
            {
                b.Append(c);
            }
        }

        return b.Append('"').ToString();
    }

    internal static bool IsValidId(string s)
    {
        if (s.Length == 0)
        {
            return false;
        }

        foreach (char c in s)
        {
            bool ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9')
                || c == '.' || c == '_' || c == '/' || c == '-';
            if (!ok)
            {
                return false;
            }
        }

        return true;
    }

    private static bool IsValidFieldName(string s)
    {
        if (s.Length == 0 || s[0] < 'a' || s[0] > 'z')
        {
            return false;
        }

        for (int i = 1; i < s.Length; i++)
        {
            char c = s[i];
            if (!((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_'))
            {
                return false;
            }
        }

        return true;
    }

    private static int CanonicalNat(string s)
    {
        if (s.Length == 0)
        {
            throw new InvalidTfvException("empty count");
        }

        foreach (char c in s)
        {
            if (c < '0' || c > '9')
            {
                throw new InvalidTfvException("non-digit in count " + Q(s));
            }
        }

        if (s.Length > 1 && s[0] == '0')
        {
            throw new InvalidTfvException("leading zero in count " + Q(s));
        }

        if (s.Length > 9)
        {
            throw new InvalidTfvException("count " + Q(s) + " too large");
        }

        return int.Parse(s, CultureInfo.InvariantCulture);
    }

    private static byte[]? LowerHexBytes(string s)
    {
        if (s.Length % 2 != 0)
        {
            return null;
        }

        byte[] output = new byte[s.Length / 2];
        for (int i = 0; i < s.Length; i += 2)
        {
            int hi = HexVal(s[i]);
            int lo = HexVal(s[i + 1]);
            if (hi < 0 || lo < 0)
            {
                return null;
            }

            output[i / 2] = (byte)((hi << 4) | lo);
        }

        return output;
    }

    private static int HexVal(char c)
    {
        if (c >= '0' && c <= '9')
        {
            return c - '0';
        }

        if (c >= 'a' && c <= 'f')
        {
            return c - 'a' + 10;
        }

        return -1;
    }

    private static void ValidateInt(string body)
    {
        bool neg = body.StartsWith('-');
        string digits = neg ? body.Substring(1) : body;
        if (digits.Length == 0)
        {
            throw new InvalidTfvException("empty integer");
        }

        foreach (char c in digits)
        {
            if (c < '0' || c > '9')
            {
                throw new InvalidTfvException("non-digit in integer " + Q(body));
            }
        }

        if (digits[0] == '0' && (digits.Length > 1 || neg))
        {
            throw new InvalidTfvException("non-canonical integer " + Q(body));
        }

        if (digits.Length > TfvValidator.MaxIntDigits)
        {
            throw new InvalidTfvException("integer of " + digits.Length + " digits exceeds " + TfvValidator.MaxIntDigits);
        }
    }
}
