/// Unit and contract tests for CodingAdventures.TestBootstrap.FSharp.Tfv (TF01m section 4).
module CodingAdventures.TestBootstrap.FSharp.Tests.TfvTests

open System
open System.Collections.Generic
open System.Numerics
open CodingAdventures.TestBootstrap.FSharp.Tfv
open Xunit

[<Fact>]
let ``constructors, accessors, and defensive byte copies behave as specified`` () =
    Assert.True(Tfv.isNullVal Tfv.ofNull)
    Assert.False(Tfv.isNullVal (Tfv.ofBool true))
    Assert.Equal(Some true, Tfv.asBool (Tfv.ofBool true))
    Assert.Equal(None, Tfv.asBool Tfv.ofNull)

    Assert.Equal(Some 42I, Tfv.asBigInteger (Tfv.ofInt64 42L))
    Assert.Equal(None, Tfv.asBigInteger Tfv.ofNull)
    Assert.Equal(Some 100UL, Tfv.asUInt64 (Tfv.ofUInt64 100UL))
    Assert.Equal(None, Tfv.asUInt64 (Tfv.ofInt64 -1L))
    Assert.Equal(None, Tfv.asUInt64 (Tfv.ofInt (bigint UInt64.MaxValue + 1I)))
    Assert.Equal(None, Tfv.asUInt64 Tfv.ofNull)

    let bits = 0x8000_0000_0000_0000UL
    Assert.Equal(Some bits, Tfv.asF64Bits (Tfv.ofF64Bits bits))
    Assert.Equal(None, Tfv.asF64Bits Tfv.ofNull)
    Assert.Equal(Some -0.0, Tfv.asDouble (Tfv.ofDouble -0.0))
    Assert.Equal(None, Tfv.asDouble Tfv.ofNull)

    let raw = [| 1uy; 2uy; 3uy |]
    let bval = Tfv.ofBytes raw
    raw.[0] <- 99uy
    let extracted = Tfv.asBytes bval
    Assert.True(extracted.IsSome)
    Assert.Equal<byte[]>([| 1uy; 2uy; 3uy |], extracted.Value)
    extracted.Value.[1] <- 88uy
    Assert.Equal<byte[]>([| 1uy; 2uy; 3uy |], (Tfv.asBytes bval).Value)
    Assert.Equal(None, Tfv.asBytes Tfv.ofNull)

    Assert.Equal(Some "hello", Tfv.asText (Tfv.ofText "hello"))
    Assert.Equal(None, Tfv.asText Tfv.ofNull)

    let listVal = Tfv.ofList [ Tfv.ofInt64 1L; Tfv.ofText "a" ]
    Assert.Equal(Some [ Tfv.ofInt64 1L; Tfv.ofText "a" ], Tfv.asList listVal)
    Assert.Equal(None, Tfv.asList Tfv.ofNull)

    let mapVal = Tfv.ofMap [ (Tfv.ofText "k", Tfv.ofBool true) ]
    Assert.Equal(Some [ (Tfv.ofText "k", Tfv.ofBool true) ], Tfv.asMap mapVal)
    Assert.Equal(None, Tfv.asMap Tfv.ofNull)

[<Fact>]
let ``boundaries reject >1000-digit ints, lone surrogates, duplicate NaN map keys, and null args`` () =
    let exact1000 = BigInteger.Parse("1" + String('0', 999))
    Assert.Equal("I" + exact1000.ToString(), Tfv.encode (Tfv.ofInt exact1000))

    let over1000 = BigInteger.Parse("1" + String('0', 1000))
    Assert.Throws<ArgumentOutOfRangeException>(fun () -> Tfv.ofInt over1000 |> ignore) |> ignore
    Assert.Throws<ArgumentOutOfRangeException>(fun () -> Tfv.encode (TfvValue.Int over1000) |> ignore) |> ignore

    let loneSurrogate = string (char 0xD800)
    Assert.Throws<ArgumentException>(fun () -> Tfv.ofText loneSurrogate |> ignore) |> ignore

    let nan1 = Tfv.ofF64Bits 0x7ff8_0000_0000_0000UL
    let nan2 = Tfv.ofF64Bits 0x7ff0_0000_0000_0001UL
    Assert.Throws<ArgumentException>(fun () -> Tfv.ofMap [ (nan1, Tfv.ofInt64 1L); (nan2, Tfv.ofInt64 2L) ] |> ignore) |> ignore

    Assert.Throws<ArgumentNullException>(fun () -> Tfv.ofBytes null |> ignore) |> ignore
    Assert.Throws<ArgumentNullException>(fun () -> Tfv.ofList null |> ignore) |> ignore
    Assert.Throws<ArgumentNullException>(fun () -> Tfv.ofMap null |> ignore) |> ignore
    Assert.Throws<ArgumentNullException>(fun () -> Tfv.encodeFile null |> ignore) |> ignore
    Assert.Throws<ArgumentNullException>(fun () -> Tfv.encode (TfvValue.Bytes null) |> ignore) |> ignore

    let rec1 = { Id = "r1"; Fields = [ { Name = "a"; Value = Tfv.ofInt64 1L } ] }
    Assert.Equal(Some(Tfv.ofInt64 1L), rec1.Field("a"))
    Assert.Equal(None, rec1.Field("b"))
    Assert.Throws<ArgumentNullException>(fun () -> rec1.Field(null) |> ignore) |> ignore

[<Fact>]
let ``canonical f64 and valuesEqual follow TF01 section 3.1`` () =
    Assert.Equal(Tfv.canonicalNanBits, Tfv.canonicalF64Bits 0x7ff0_0000_0000_0001UL)
    Assert.Equal(0x7ff0_0000_0000_0000UL, Tfv.canonicalF64Bits 0x7ff0_0000_0000_0000UL) // +inf unchanged
    Assert.Equal(0x8000_0000_0000_0000UL, Tfv.canonicalF64Bits 0x8000_0000_0000_0000UL) // -0.0 unchanged

    Assert.True(Tfv.f64Equals Double.NaN (BitConverter.Int64BitsToDouble(0x7ff0_0000_0000_0001L)))
    Assert.False(Tfv.f64Equals -0.0 +0.0)

    Assert.True(Tfv.valuesEqual TfvValue.Null TfvValue.Null)
    Assert.False(Tfv.valuesEqual (Tfv.ofInt64 1L) (Tfv.ofDouble 1.0))
    Assert.False(Tfv.valuesEqual (Tfv.ofBytes [| 0x61uy |]) (Tfv.ofText "a"))

    // Map order independence including >8 entries (hash-table path in C# TfvCodec)
    let entriesA = [ for i in 1 .. 12 -> (Tfv.ofInt64 (int64 i), Tfv.ofInt64 (int64 (i * 10))) ]
    let entriesB = List.rev entriesA
    Assert.True(Tfv.valuesEqual (Tfv.ofMap entriesA) (Tfv.ofMap entriesB))

[<Fact>]
let ``parseFile, validate, isValid, and encodeFile round-trip canonical TFV`` () =
    let doc =
        String.concat "\n" [
            "tfv 1"
            ""
            "# comment with \r CR is allowed per TF01 §8.1"
            "alpha R2 Ka N Kb T"
            "beta R3 Kc F Kd I-42 Ke D8000000000000000"
            "gamma R3 Kf X00ff Kg S6869 Kh L2 I1 M1 S61 T"
            ""
        ]

    Assert.True(Tfv.isValid doc)
    Tfv.validate doc
    let parsed = Tfv.parseFile doc
    Assert.Equal(3, parsed.Length)
    Assert.Equal("alpha", parsed.[0].Id)
    Assert.Equal("alpha R2 Ka N Kb T", Tfv.encodeRecord parsed.[0])

    let roundTripped = Tfv.encodeFile parsed
    Assert.Equal<TfvRecord list>(parsed, Tfv.parseFile roundTripped)

    // Depth 64 accepted, depth 65 rejected
    let wrapDepth (d: int) =
        "tfv 1\nd R1 Kv " + String.replicate d "L1 " + "N\n"
    Assert.True(Tfv.isValid (wrapDepth 64))
    Assert.False(Tfv.isValid (wrapDepth 65))
    Assert.Throws<InvalidTfvException>(fun () -> Tfv.validate (wrapDepth 65)) |> ignore

    // MaxInput boundary
    let oversized = "tfv 1\n" + String(' ', Tfv.maxInput)
    Assert.False(Tfv.isValid oversized)
    Assert.Throws<InvalidTfvException>(fun () -> Tfv.validate oversized) |> ignore

[<Fact>]
let ``fromObj converts F# options, tuples, maps, lists, sets, unsigned ints, and rejects invalid inputs`` () =
    Assert.Equal(TfvValue.Null, Tfv.fromObj null)
    Assert.Equal(TfvValue.Null, Tfv.fromObj (box (None: int option)))
    Assert.Equal(TfvValue.Int 7I, Tfv.fromObj (box (Some 7)))
    Assert.Equal(TfvValue.Int 7I, Tfv.fromObj (box (TfvValue.Int 7I)))
    Assert.Equal(TfvValue.Int 7I, Tfv.fromObj (box (CodingAdventures.TestBootstrap.Tfv.TfvValue.FromInt64(7L))))
    Assert.Equal(TfvValue.Bool true, Tfv.fromObj (box true))
    Assert.Equal(TfvValue.Int -5I, Tfv.fromObj (box -5y))
    Assert.Equal(TfvValue.Int 5I, Tfv.fromObj (box 5uy))
    Assert.Equal(TfvValue.Int -5I, Tfv.fromObj (box -5s))
    Assert.Equal(TfvValue.Int 5I, Tfv.fromObj (box 5us))
    Assert.Equal(TfvValue.Int -5I, Tfv.fromObj (box -5))
    Assert.Equal(TfvValue.Int 5I, Tfv.fromObj (box 5u))
    Assert.Equal(TfvValue.Int -5I, Tfv.fromObj (box -5L))
    Assert.Equal(TfvValue.Int 5I, Tfv.fromObj (box 5UL))
    Assert.Equal(TfvValue.Int 99I, Tfv.fromObj (box 99I))
    Assert.Equal(Tfv.ofDouble 1.5, Tfv.fromObj (box 1.5f))
    Assert.Equal(Tfv.ofDouble 1.5, Tfv.fromObj (box 1.5))
    Assert.Equal(TfvValue.Text "hi", Tfv.fromObj (box "hi"))
    Assert.Equal(TfvValue.Bytes [| 1uy; 2uy |], Tfv.fromObj (box [| 1uy; 2uy |]))
    Assert.Equal(TfvValue.Bytes [| 3uy; 4uy |], Tfv.fromObj (box (ReadOnlyMemory<byte>([| 3uy; 4uy |]))))

    // F# tuple & struct tuple
    let tupleVal = Tfv.fromObj (box (1, "two", true))
    Assert.Equal(TfvValue.List [ TfvValue.Int 1I; TfvValue.Text "two"; TfvValue.Bool true ], tupleVal)
    let structTupleVal = Tfv.fromObj (box struct (10, 20))
    Assert.Equal(TfvValue.List [ TfvValue.Int 10I; TfvValue.Int 20I ], structTupleVal)

    // F# list, Set, Map
    Assert.Equal(TfvValue.List [ TfvValue.Int 1I; TfvValue.Int 2I ], Tfv.fromObj (box [ 1; 2 ]))
    Assert.Equal(TfvValue.List [ TfvValue.Int 1I; TfvValue.Int 2I ], Tfv.fromObj (box (set [ 1; 2 ])))
    let mapVal = Tfv.fromObj (box (Map.ofList [ ("a", 1); ("b", 2) ]))
    Assert.True(Tfv.valuesEqual mapVal (Tfv.ofMap [ (TfvValue.Text "b", TfvValue.Int 2I); (TfvValue.Text "a", TfvValue.Int 1I) ]))

    // Unsupported object
    Assert.Throws<ArgumentException>(fun () -> Tfv.fromObj (obj ()) |> ignore) |> ignore

    // Excessive nesting depth in list, tuple, and dictionary
    let mutable deepList : obj = box []
    for _ in 1 .. Tfv.maxDepth + 1 do
        deepList <- box [ deepList ]
    Assert.Throws<ArgumentException>(fun () -> Tfv.fromObj deepList |> ignore) |> ignore

    let mutable deepDict : obj = box (Dictionary<string, obj>())
    for _ in 1 .. Tfv.maxDepth + 1 do
        let d = Dictionary<string, obj>()
        d.["k"] <- deepDict
        deepDict <- box d
    Assert.Throws<ArgumentException>(fun () -> Tfv.fromObj deepDict |> ignore) |> ignore
