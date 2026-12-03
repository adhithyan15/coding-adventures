// ===========================================================================
// CodingAdventures.TestBootstrap.FSharp.Tfv: TFV v1 typed AST & codec binding
// ===========================================================================
//
// This file binds the TFV v1 strict parser, canonical encoder, IEEE-754 f64
// bit canonicalisation, and deep-equality engine from `CodingAdventures.TestBootstrap.Tfv`
// (TF01m section 4, TF01h section 4).
//
//        F# code ──►  TfvValue / TfvRecord / Tfv.*   (idiomatic F# DU & helpers)
//                          │ delegates
//                          ▼
//                     C# engine (TfvCodec / TfvValidator / TfvValue)
//
// What this file owns:   F# discriminated union `TfvValue`, record `TfvRecord`,
//                        type-safe smart constructors/accessors, and `fromObj`
//                        for F# `option`, tuples (`ITuple`), `Map`, `list`, `Set`.
// What it delegates:     strict lexical/UTF-8/depth/digit parsing, canonical
//                        encoding, NaN canonicalisation, and TF01 §3.1 deep equality.

namespace CodingAdventures.TestBootstrap.FSharp.Tfv

open System
open System.Collections
open System.Collections.Generic
open System.Runtime.CompilerServices

[<AutoOpen>]
module internal TfvEngineTypes =
    type CsTfvKind = CodingAdventures.TestBootstrap.Tfv.TfvKind
    type CsTfvValue = CodingAdventures.TestBootstrap.Tfv.TfvValue
    type CsTfvRecord = CodingAdventures.TestBootstrap.Tfv.TfvRecord
    type CsTfvCodec = CodingAdventures.TestBootstrap.Tfv.TfvCodec
    type CsTfvValidator = CodingAdventures.TestBootstrap.Tfv.TfvValidator

/// <summary>Exception thrown when a TFV v1 document violates TF01 syntax, UTF-8, depth, or digit bounds.</summary>
type InvalidTfvException = CodingAdventures.TestBootstrap.Tfv.InvalidTfvException

/// <summary>
/// An immutable value in the TFV v1 typed AST (TF01 section 2.2).
/// </summary>
[<RequireQualifiedAccess>]
type TfvValue =
    /// <summary>TFV null (<c>N</c>).</summary>
    | Null
    /// <summary>TFV boolean (<c>T</c> or <c>F</c>).</summary>
    | Bool of bool
    /// <summary>TFV arbitrary-precision integer (<c>I&lt;int&gt;</c>, at most 1,000 decimal digits).</summary>
    | Int of bigint
    /// <summary>TFV IEEE-754 float64 (<c>D&lt;16 hex&gt;</c>) carrying its exact raw 64-bit pattern.</summary>
    | F64 of uint64
    /// <summary>TFV byte string (<c>X&lt;hex&gt;</c>).</summary>
    | Bytes of byte[]
    /// <summary>TFV strict UTF-8 text (<c>S&lt;hex&gt;</c>).</summary>
    | Text of string
    /// <summary>TFV ordered list (<c>L&lt;n&gt; ...</c>).</summary>
    | List of TfvValue list
    /// <summary>TFV ordered map entries (<c>M&lt;n&gt; ...</c>) with deep-equal-distinct keys.</summary>
    | Map of (TfvValue * TfvValue) list

/// <summary>One named field inside a <see cref="TfvRecord"/>.</summary>
type TfvField = { Name: string; Value: TfvValue }

/// <summary>One record line in a TFV v1 document: an identifier and its ordered named fields.</summary>
type TfvRecord =
    { Id: string
      Fields: TfvField list }

    /// <summary>Returns the value of the field named <paramref name="name"/>, or <c>None</c> if absent.</summary>
    member this.Field(name: string) : TfvValue option =
        if isNull name then
            raise (ArgumentNullException(nameof name))
        this.Fields |> List.tryPick (fun f -> if String.Equals(f.Name, name, StringComparison.Ordinal) then Some f.Value else None)

/// <summary>Internal bijection between the F# <see cref="TfvValue"/> union and the C# engine's <c>TfvValue</c>.</summary>
module internal TfvConvert =

    let rec toEngine (value: TfvValue) : CsTfvValue =
        match value with
        | TfvValue.Null -> CsTfvValue.Null
        | TfvValue.Bool b -> CsTfvValue.FromBool(b)
        | TfvValue.Int n -> CsTfvValue.FromInt(n)
        | TfvValue.F64 bits -> CsTfvValue.FromF64Bits(bits)
        | TfvValue.Bytes bs ->
            if isNull bs then
                raise (ArgumentNullException("bytes"))
            CsTfvValue.FromBytes(bs)
        | TfvValue.Text s -> CsTfvValue.FromText(s)
        | TfvValue.List items ->
            items |> Seq.map toEngine |> CsTfvValue.FromList
        | TfvValue.Map entries ->
            entries
            |> Seq.map (fun (k, v) -> KeyValuePair<CsTfvValue, CsTfvValue>(toEngine k, toEngine v))
            |> CsTfvValue.FromMap

    let rec ofEngine (value: CsTfvValue) : TfvValue =
        match value.Kind with
        | CsTfvKind.Null -> TfvValue.Null
        | CsTfvKind.Bool -> TfvValue.Bool(value.AsBool().Value)
        | CsTfvKind.Int -> TfvValue.Int(value.AsBigInteger().Value)
        | CsTfvKind.F64 -> TfvValue.F64(value.AsF64Bits().Value)
        | CsTfvKind.Bytes -> TfvValue.Bytes(value.AsBytes())
        | CsTfvKind.Text -> TfvValue.Text(value.AsText())
        | CsTfvKind.List ->
            value.AsList() |> Seq.map ofEngine |> List.ofSeq |> TfvValue.List
        | CsTfvKind.Map ->
            value.AsMap()
            |> Seq.map (fun kv -> ofEngine kv.Key, ofEngine kv.Value)
            |> List.ofSeq
            |> TfvValue.Map
        | other -> failwithf "unexpected TfvKind: %A" other

    let recordToEngine (record: TfvRecord) : CsTfvRecord =
        let fields =
            record.Fields
            |> Seq.map (fun f -> KeyValuePair<string, CsTfvValue>(f.Name, toEngine f.Value))
            |> ResizeArray
        CsTfvRecord(record.Id, fields)

    let recordOfEngine (record: CsTfvRecord) : TfvRecord =
        { Id = record.Id
          Fields =
            record.Fields
            |> Seq.map (fun kv -> { Name = kv.Key; Value = ofEngine kv.Value })
            |> List.ofSeq }

/// <summary>
/// Strict TFV v1 parser, validator, canonical encoder, and deep-equality engine
/// (TF01m section 4), delegating bit-exact parsing and comparison to the C# engine.
/// </summary>
[<RequireQualifiedAccess>]
module Tfv =

    /// <summary>The exact first line of every TFV v1 file (<c>"tfv 1"</c>).</summary>
    [<Literal>]
    let header = CsTfvValidator.Header

    /// <summary>Deepest container nesting accepted (outermost container is depth 1).</summary>
    [<Literal>]
    let maxDepth = CsTfvValidator.MaxDepth

    /// <summary>Maximum decimal digits of an integer token (sign excluded).</summary>
    [<Literal>]
    let maxIntDigits = CsTfvValidator.MaxIntDigits

    /// <summary>Maximum document length in characters accepted by <see cref="validate"/>.</summary>
    [<Literal>]
    let maxInput = CsTfvValidator.MaxInput

    /// <summary>Canonical quiet NaN bit pattern used by TF01 deep equality.</summary>
    [<Literal>]
    let canonicalNanBits = CsTfvCodec.CanonicalNanBits

    // ---- Smart constructors ---------------------------------------------------------------------

    /// <summary>The TFV null value (<c>N</c>).</summary>
    let ofNull : TfvValue = TfvValue.Null

    /// <summary>Constructs a TFV boolean (<c>T</c> or <c>F</c>).</summary>
    let ofBool (value: bool) : TfvValue = TfvValue.Bool value

    /// <summary>Constructs a TFV integer, rejecting integers exceeding <see cref="maxIntDigits"/> decimal digits.</summary>
    let ofInt (value: bigint) : TfvValue =
        CsTfvValue.FromInt(value) |> ignore
        TfvValue.Int value

    /// <summary>Constructs a TFV integer from a signed 64-bit integer.</summary>
    let ofInt64 (value: int64) : TfvValue = TfvValue.Int(bigint value)

    /// <summary>Constructs a TFV integer from an unsigned 64-bit integer.</summary>
    let ofUInt64 (value: uint64) : TfvValue = TfvValue.Int(bigint value)

    /// <summary>Constructs a TFV IEEE-754 float64 value from its exact raw 64-bit pattern.</summary>
    let ofF64Bits (bits: uint64) : TfvValue = TfvValue.F64 bits

    /// <summary>Constructs a TFV IEEE-754 float64 value from <paramref name="value"/> using raw bit representation.</summary>
    let ofDouble (value: float) : TfvValue =
        TfvValue.F64(BitConverter.DoubleToUInt64Bits(value))

    /// <summary>Constructs a TFV byte-string value, defensively copying <paramref name="bytes"/>.</summary>
    let ofBytes (bytes: byte[]) : TfvValue =
        if isNull bytes then
            raise (ArgumentNullException(nameof bytes))
        TfvValue.Bytes(Array.copy bytes)

    /// <summary>Constructs a strict UTF-8 TFV text value, rejecting lone UTF-16 surrogates.</summary>
    let ofText (text: string) : TfvValue =
        CsTfvValue.FromText(text) |> ignore
        TfvValue.Text text

    /// <summary>Constructs an ordered TFV list value.</summary>
    let ofList (items: TfvValue seq) : TfvValue =
        if isNull items then
            raise (ArgumentNullException(nameof items))
        TfvValue.List(List.ofSeq items)

    /// <summary>Constructs an ordered TFV map value, rejecting duplicate keys under <see cref="valuesEqual"/>.</summary>
    let ofMap (entries: (TfvValue * TfvValue) seq) : TfvValue =
        if isNull entries then
            raise (ArgumentNullException(nameof entries))
        let listEntries = List.ofSeq entries
        TfvValue.Map listEntries |> TfvConvert.toEngine |> ignore
        TfvValue.Map listEntries

    // ---- Typed accessors ------------------------------------------------------------------------

    /// <summary>True when <paramref name="value"/> is <see cref="TfvValue.Null"/>.</summary>
    let isNullVal (value: TfvValue) : bool =
        match value with
        | TfvValue.Null -> true
        | _ -> false

    /// <summary>Extracts the boolean when <paramref name="value"/> is <see cref="TfvValue.Bool"/>.</summary>
    let asBool (value: TfvValue) : bool option =
        match value with
        | TfvValue.Bool b -> Some b
        | _ -> None

    /// <summary>Extracts the integer when <paramref name="value"/> is <see cref="TfvValue.Int"/>.</summary>
    let asBigInteger (value: TfvValue) : bigint option =
        match value with
        | TfvValue.Int n -> Some n
        | _ -> None

    /// <summary>Extracts the integer as <c>uint64</c> if <paramref name="value"/> is <see cref="TfvValue.Int"/> and in <c>[0, 2^64 - 1]</c>.</summary>
    let asUInt64 (value: TfvValue) : uint64 option =
        match value with
        | TfvValue.Int n when n.Sign >= 0 && n <= bigint UInt64.MaxValue -> Some(uint64 n)
        | _ -> None

    /// <summary>Extracts the raw 64-bit IEEE-754 pattern when <paramref name="value"/> is <see cref="TfvValue.F64"/>.</summary>
    let asF64Bits (value: TfvValue) : uint64 option =
        match value with
        | TfvValue.F64 bits -> Some bits
        | _ -> None

    /// <summary>Extracts the <c>float</c> when <paramref name="value"/> is <see cref="TfvValue.F64"/>.</summary>
    let asDouble (value: TfvValue) : float option =
        match value with
        | TfvValue.F64 bits -> Some(BitConverter.UInt64BitsToDouble(bits))
        | _ -> None

    /// <summary>Returns a fresh copy of the bytes when <paramref name="value"/> is <see cref="TfvValue.Bytes"/>.</summary>
    let asBytes (value: TfvValue) : byte[] option =
        match value with
        | TfvValue.Bytes bs -> Some(Array.copy bs)
        | _ -> None

    /// <summary>Extracts the UTF-8 string when <paramref name="value"/> is <see cref="TfvValue.Text"/>.</summary>
    let asText (value: TfvValue) : string option =
        match value with
        | TfvValue.Text s -> Some s
        | _ -> None

    /// <summary>Extracts the items when <paramref name="value"/> is <see cref="TfvValue.List"/>.</summary>
    let asList (value: TfvValue) : TfvValue list option =
        match value with
        | TfvValue.List items -> Some items
        | _ -> None

    /// <summary>Extracts the entries when <paramref name="value"/> is <see cref="TfvValue.Map"/>.</summary>
    let asMap (value: TfvValue) : (TfvValue * TfvValue) list option =
        match value with
        | TfvValue.Map entries -> Some entries
        | _ -> None

    // ---- Codec & equality -----------------------------------------------------------------------

    /// <summary>True when <paramref name="text"/> is a well-formed TFV v1 document within <see cref="maxInput"/>. Never throws.</summary>
    let isValid (text: string) : bool = CsTfvValidator.IsValid(text)

    /// <summary>Validates <paramref name="text"/> as TFV v1 within <see cref="maxInput"/> chars, throwing <see cref="InvalidTfvException"/> on error.</summary>
    let validate (text: string) : unit = CsTfvValidator.Validate(text)

    /// <summary>Strictly parses a TFV v1 document into typed <see cref="TfvRecord"/> values.</summary>
    let parseFile (text: string) : TfvRecord list =
        CsTfvCodec.ParseFile(text) |> Seq.map TfvConvert.recordOfEngine |> List.ofSeq

    /// <summary>Encodes a single <see cref="TfvValue"/> into canonical TFV token notation.</summary>
    let encode (value: TfvValue) : string =
        value |> TfvConvert.toEngine |> CsTfvCodec.Encode

    /// <summary>Encodes a <see cref="TfvRecord"/> into its canonical single-line TFV representation.</summary>
    let encodeRecord (record: TfvRecord) : string =
        record |> TfvConvert.recordToEngine |> CsTfvCodec.EncodeRecord

    /// <summary>Encodes a sequence of <see cref="TfvRecord"/>s into a complete TFV v1 document.</summary>
    let encodeFile (records: TfvRecord seq) : string =
        if isNull records then
            raise (ArgumentNullException(nameof records))
        records |> Seq.map TfvConvert.recordToEngine |> CsTfvCodec.EncodeFile

    /// <summary>Canonicalizes IEEE-754 float64 bits so every NaN collapses to <see cref="canonicalNanBits"/> while <c>-0.0</c> and <c>+0.0</c> stay distinct.</summary>
    let canonicalF64Bits (bits: uint64) : uint64 = CsTfvCodec.CanonicalF64Bits(bits)

    /// <summary>Compares two <c>float</c> values under TF01 canonical bit equality (<c>NaN = NaN</c>, <c>-0.0 &lt;&gt; +0.0</c>).</summary>
    let f64Equals (a: float) (b: float) : bool =
        canonicalF64Bits (BitConverter.DoubleToUInt64Bits(a)) = canonicalF64Bits (BitConverter.DoubleToUInt64Bits(b))

    /// <summary>Pure TF01 §3.1 deep equality across all eight TFV value kinds.</summary>
    let valuesEqual (actual: TfvValue) (expected: TfvValue) : bool =
        CsTfvCodec.ValuesEqual(TfvConvert.toEngine actual, TfvConvert.toEngine expected)

    // ---- Host conversion ------------------------------------------------------------------------

    let internal tryDictionaryEntries (value: obj) : (obj * obj) list option =
        match value with
        | :? IDictionary as dict ->
            Some
                [ for entryObj in dict do
                    let entry = entryObj :?> DictionaryEntry
                    yield (entry.Key, entry.Value) ]
        | :? IEnumerable as seqVal ->
            let t = value.GetType()
            let isGenericDict =
                t.GetInterfaces()
                |> Array.exists (fun iface ->
                    iface.IsGenericType
                    && (iface.GetGenericTypeDefinition() = typedefof<IReadOnlyDictionary<_, _>>
                        || iface.GetGenericTypeDefinition() = typedefof<IDictionary<_, _>>))
            if not isGenericDict then
                None
            else
                Some
                    [ for item in seqVal do
                        let itemType = item.GetType()
                        let k = itemType.GetProperty("Key").GetValue(item)
                        let v = itemType.GetProperty("Value").GetValue(item)
                        yield (k, v) ]
        | _ -> None

    let rec private convertObj (depth: int) (value: obj) : TfvValue =
        match value with
        | null -> TfvValue.Null
        | :? TfvValue as tfv -> tfv
        | :? CsTfvValue as cs -> TfvConvert.ofEngine cs
        | :? bool as b -> TfvValue.Bool b
        | :? sbyte as i8 -> ofInt64 (int64 i8)
        | :? byte as u8 -> ofUInt64 (uint64 u8)
        | :? int16 as i16 -> ofInt64 (int64 i16)
        | :? uint16 as u16 -> ofUInt64 (uint64 u16)
        | :? int32 as i32 -> ofInt64 (int64 i32)
        | :? uint32 as u32 -> ofUInt64 (uint64 u32)
        | :? int64 as i64 -> ofInt64 i64
        | :? uint64 as u64 -> ofUInt64 u64
        | :? bigint as big -> ofInt big
        | :? float32 as f32 -> ofDouble (float f32)
        | :? float as f64 -> ofDouble f64
        | :? string as s -> ofText s
        | :? (byte[]) as bs -> ofBytes bs
        | :? ReadOnlyMemory<byte> as mem -> ofBytes (mem.ToArray())
        | :? ITuple as tup ->
            if depth + 1 > maxDepth then
                raise (ArgumentException(sprintf "nesting deeper than %d" maxDepth))
            let items =
                [ for i in 0 .. tup.Length - 1 do
                    yield convertObj (depth + 1) tup.[i] ]
            TfvValue.List items
        | other ->
            match tryDictionaryEntries other with
            | Some rawEntries ->
                if depth + 1 > maxDepth then
                    raise (ArgumentException(sprintf "nesting deeper than %d" maxDepth))
                let entries =
                    rawEntries
                    |> List.map (fun (k, v) -> (convertObj (depth + 1) k, convertObj (depth + 1) v))
                ofMap entries
            | None ->
                match other with
                | :? IEnumerable as seqVal ->
                    if depth + 1 > maxDepth then
                        raise (ArgumentException(sprintf "nesting deeper than %d" maxDepth))
                    let items =
                        [ for item in seqVal do
                            yield convertObj (depth + 1) item ]
                    TfvValue.List items
                | _ ->
                    let t = other.GetType()
                    if t.IsGenericType && t.GetGenericTypeDefinition() = typedefof<option<_>> then
                        let inner = t.GetProperty("Value").GetValue(other)
                        convertObj depth inner
                    else
                        raise (ArgumentException(sprintf "unsupported value type %s" t.FullName, nameof value))

    /// <summary>
    /// Converts a .NET or F# value into a <see cref="TfvValue"/> up to <see cref="maxDepth"/>,
    /// handling <c>option</c>, tuples (<c>ITuple</c>), <c>Map</c>, <c>list</c>, <c>Set</c>,
    /// arrays, unsigned integers, <c>bigint</c>, and <c>ReadOnlyMemory&lt;byte&gt;</c>.
    /// </summary>
    let fromObj (value: obj) : TfvValue = convertObj 0 value
