// ===========================================================================
// CodingAdventures.TestBootstrap.FSharp.Expect: Level 1 matchers (TF01m §7)
// ===========================================================================
//
// Provides fluent (`expect(x).toEqual(y)`) and pipe-friendly
// (`expect x |> Expect.toEqual y`) Level 1 assertions built on TF01 canonical
// IEEE-754 bit equality, TF01 deep equality (`Tfv.valuesEqual`), and closed
// failure IDs (`not-deep-equal`, `no-error`, `wrong-error`).

namespace CodingAdventures.TestBootstrap.FSharp.L0

open System
open System.Collections
open System.Collections.Generic
open System.Globalization
open CodingAdventures.TestBootstrap.FSharp.Tfv

/// <summary>
/// Exception thrown by Level 1 <see cref="Expectation{T}"/> matchers on failure.
/// Aliased to <c>CodingAdventures.TestBootstrap.L0.AssertionFailedException</c> so both F# and
/// C# suites catch the exact same exception type.
/// </summary>
type BootstrapAssertionError = CodingAdventures.TestBootstrap.L0.AssertionFailedException

/// <summary>Fluent Level 1 matcher chain around a subject value of type <typeparamref name="T"/>.</summary>
[<Sealed>]
type Expectation<'T> internal (actual: 'T, isNot: bool) =

    let check (passed: bool) (message: string) (expected: obj) (failureId: string) =
        let effective = if isNot then not passed else passed
        if not effective then
            let finalMsg = if isNot then "not " + message else message
            raise (BootstrapAssertionError(finalMsg, box actual, expected, failureId))

    let sameValue (left: 'T) (right: 'T) : bool =
        match box left, box right with
        | (:? float as dl), (:? float as dr) -> Tfv.f64Equals dl dr
        | (:? float32 as fl), (:? float32 as fr) -> Tfv.f64Equals (float fl) (float fr)
        | _ -> EqualityComparer<'T>.Default.Equals(left, right)

    let compareValues (left: 'T) (right: 'T) : int =
        match box left with
        | :? IComparable<'T> as typed -> typed.CompareTo(right)
        | :? IComparable as cmp -> cmp.CompareTo(box right)
        | _ ->
            raise (BootstrapAssertionError(sprintf "type %s is not comparable" typeof<'T>.Name, box left, box right))

    let countEnumerable (seqVal: IEnumerable) : int =
        let mutable count = 0
        let e = seqVal.GetEnumerator()
        try
            while e.MoveNext() do
                count <- count + 1
            count
        finally
            match e with
            | :? IDisposable as d -> d.Dispose()
            | _ -> ()

    let invokeAndCapture () : exn option =
        let action : unit -> unit =
            match box actual with
            | :? (unit -> unit) as fn -> fn
            | :? Action as act -> fun () -> act.Invoke()
            | _ -> raise (BootstrapAssertionError("toThrow requires a throwing function or Action", box actual))
        try
            action ()
            None
        with ex when Safe.recoverable ex ->
            Some ex

    let checkOption (wantSome: bool) =
        let t = typeof<'T>
        if not (t.IsGenericType && t.GetGenericTypeDefinition() = typedefof<option<_>>) then
            let name = if wantSome then "toBeSome" else "toBeNone"
            raise (BootstrapAssertionError(sprintf "%s requires an option<'T> subject" name, box actual))
        let isSome = not (isNull (box actual))
        if wantSome then
            check isSome (sprintf "expected %s to be Some" (Safe.safeString (box actual))) null FailureId.notDeepEqual
        else
            check (not isSome) (sprintf "expected %s to be None" (Safe.safeString (box actual))) null FailureId.notDeepEqual

    /// <summary>The observed subject value.</summary>
    member _.Actual : 'T = actual

    /// <summary>True when negation is active for the next assertion.</summary>
    member _.IsNot : bool = isNot

    /// <summary>Returns an inverted expectation whose next assertion requires the opposite outcome.</summary>
    member _.not_ : Expectation<'T> = Expectation<'T>(actual, not isNot)

    /// <summary>Alias for <see cref="not_"/>.</summary>
    member this.Not : Expectation<'T> = this.not_

    /// <summary>
    /// Value identity: compares <c>float</c>/<c>float32</c> with canonical IEEE-754 bit equality
    /// (<c>-0.0 &lt;&gt; +0.0</c>, <c>NaN = NaN</c>) and other values with <see cref="EqualityComparer{T}.Default"/>.
    /// </summary>
    member _.toBe(expected: 'T) : unit =
        let pass = sameValue actual expected
        check
            pass
            (sprintf "expected %s to be %s" (Safe.safeString (box actual)) (Safe.safeString (box expected)))
            (box expected)
            FailureId.notDeepEqual

    /// <summary>Reference identity (<c>obj.ReferenceEquals</c>).</summary>
    member _.toBeSameAs(expected: obj) : unit =
        let pass = obj.ReferenceEquals(box actual, expected)
        check
            pass
            (sprintf "expected %s to be same reference as %s" (Safe.safeString (box actual)) (Safe.safeString expected))
            expected
            FailureId.notDeepEqual

    /// <summary>TF01 deep equality via <see cref="Tfv.fromObj"/> and <see cref="Tfv.valuesEqual"/>.</summary>
    member _.toEqual(expected: obj) : unit =
        let actualVal = Tfv.fromObj (box actual)
        let expectedVal = Tfv.fromObj expected
        let pass = Tfv.valuesEqual actualVal expectedVal
        check
            pass
            (sprintf "expected %s, got %s" (Tfv.encode expectedVal) (Tfv.encode actualVal))
            expected
            FailureId.notDeepEqual

    /// <summary>TF01 deep equality against an explicit <see cref="TfvValue"/>.</summary>
    member _.toDeepEqual(expected: TfvValue) : unit =
        let actualVal = Tfv.fromObj (box actual)
        let pass = Tfv.valuesEqual actualVal expected
        check
            pass
            (sprintf "expected %s, got %s" (Tfv.encode expected) (Tfv.encode actualVal))
            (box expected)
            FailureId.notDeepEqual

    /// <summary>Asserts that the subject is <c>true</c>.</summary>
    member _.toBeTrue() : unit =
        let pass =
            match box actual with
            | :? bool as b -> b
            | _ -> false
        check pass (sprintf "expected %s to be true" (Safe.safeString (box actual))) (box true) FailureId.notDeepEqual

    /// <summary>Asserts that the subject is <c>false</c>.</summary>
    member _.toBeFalse() : unit =
        let pass =
            match box actual with
            | :? bool as b -> not b
            | _ -> false
        check pass (sprintf "expected %s to be false" (Safe.safeString (box actual))) (box false) FailureId.notDeepEqual

    /// <summary>Asserts that the subject is <c>null</c>.</summary>
    member _.toBeNull() : unit =
        let pass = isNull (box actual)
        check pass (sprintf "expected %s to be null" (Safe.safeString (box actual))) null FailureId.notDeepEqual

    /// <summary>Asserts that the subject is not <c>null</c>.</summary>
    member _.toBeNotNull() : unit =
        let pass = not (isNull (box actual))
        check pass "expected value not to be null" null FailureId.notDeepEqual

    /// <summary>Asserts that an <c>option&lt;'T&gt;</c> subject is <c>Some _</c>.</summary>
    member _.toBeSome() : unit = checkOption true

    /// <summary>Asserts that an <c>option&lt;'T&gt;</c> subject is <c>None</c>.</summary>
    member _.toBeNone() : unit = checkOption false

    /// <summary>Asserts that a floating-point subject is <c>NaN</c>.</summary>
    member _.toBeNaN() : unit =
        let pass =
            match box actual with
            | :? float as d -> Double.IsNaN(d)
            | :? float32 as f -> Single.IsNaN(f)
            | _ -> false
        check pass (sprintf "expected %s to be NaN" (Safe.safeString (box actual))) null FailureId.notDeepEqual

    /// <summary>Asserts <c>actual &gt; expected</c>.</summary>
    member _.toBeGreaterThan(expected: 'T) : unit =
        let cmp = compareValues actual expected
        check
            (cmp > 0)
            (sprintf "expected %s > %s" (Safe.safeString (box actual)) (Safe.safeString (box expected)))
            (box expected)
            FailureId.notDeepEqual

    /// <summary>Asserts <c>actual &gt;= expected</c>.</summary>
    member _.toBeGreaterThanOrEqual(expected: 'T) : unit =
        let cmp = compareValues actual expected
        check
            (cmp >= 0)
            (sprintf "expected %s >= %s" (Safe.safeString (box actual)) (Safe.safeString (box expected)))
            (box expected)
            FailureId.notDeepEqual

    /// <summary>Asserts <c>actual &lt; expected</c>.</summary>
    member _.toBeLessThan(expected: 'T) : unit =
        let cmp = compareValues actual expected
        check
            (cmp < 0)
            (sprintf "expected %s < %s" (Safe.safeString (box actual)) (Safe.safeString (box expected)))
            (box expected)
            FailureId.notDeepEqual

    /// <summary>Asserts <c>actual &lt;= expected</c>.</summary>
    member _.toBeLessThanOrEqual(expected: 'T) : unit =
        let cmp = compareValues actual expected
        check
            (cmp <= 0)
            (sprintf "expected %s <= %s" (Safe.safeString (box actual)) (Safe.safeString (box expected)))
            (box expected)
            FailureId.notDeepEqual

    /// <summary>Asserts a floating-point value is within <c>10^(-precision) / 2</c> of <paramref name="expected"/>.</summary>
    member _.toBeCloseTo(expected: float, ?precision: int) : unit =
        let p = defaultArg precision 2
        let value =
            match box actual with
            | :? float as d -> d
            | :? float32 as f -> float f
            | _ -> raise (BootstrapAssertionError("toBeCloseTo requires a float or float32 subject", box actual, box expected))
        let tolerance = Math.Pow(10.0, float (-p)) / 2.0
        let pass = Math.Abs(value - expected) < tolerance
        check
            pass
            (String.Format(CultureInfo.InvariantCulture, "expected {0} to be close to {1} within tolerance {2}", value, expected, tolerance))
            (box expected)
            FailureId.notDeepEqual

    /// <summary>Asserts substring inclusion for strings, key inclusion for dictionaries/Maps, byte inclusion for <c>byte[]</c>, or element equality under <see cref="Tfv.valuesEqual"/> for sequences.</summary>
    member _.toContain(item: obj) : unit =
        let pass =
            match box actual, item with
            | (:? string as s), (:? string as sub) -> s.Contains(sub, StringComparison.Ordinal)
            | (:? (byte[]) as bytes), (:? byte as b) -> Array.contains b bytes
            | objActual, _ ->
                match Tfv.tryDictionaryEntries objActual with
                | Some entries ->
                    let target = Tfv.fromObj item
                    entries |> List.exists (fun (k, _) -> Tfv.valuesEqual (Tfv.fromObj k) target)
                | None ->
                    match objActual with
                    | :? IEnumerable as seqVal when not (objActual :? string) ->
                        let target = Tfv.fromObj item
                        let mutable found = false
                        for elem in seqVal do
                            if not found && Tfv.valuesEqual (Tfv.fromObj elem) target then
                                found <- true
                        found
                    | _ -> false
        check
            pass
            (sprintf "expected %s to contain %s" (Safe.safeString (box actual)) (Safe.safeString item))
            item
            FailureId.notDeepEqual

    /// <summary>Asserts the length or count of a string, array, collection, or sequence.</summary>
    member _.toHaveLength(expectedLength: int) : unit =
        let actualLength : int option =
            match box actual with
            | :? string as s -> Some s.Length
            | :? Array as arr -> Some arr.Length
            | :? ICollection as col -> Some col.Count
            | :? IEnumerable as seqVal -> Some(countEnumerable seqVal)
            | _ -> None
        let pass =
            match actualLength with
            | Some n -> n = expectedLength
            | None -> false
        let shown =
            match actualLength with
            | Some n -> n.ToString(CultureInfo.InvariantCulture)
            | None -> "null"
        check
            pass
            (sprintf "expected length %d, got %s" expectedLength shown)
            (box expectedLength)
            FailureId.notDeepEqual

    /// <summary>Asserts that the subject is an instance of <paramref name="expectedType"/>.</summary>
    member _.toBeInstanceOfType(expectedType: Type) : unit =
        if isNull expectedType then
            raise (ArgumentNullException(nameof expectedType))
        let pass = expectedType.IsInstanceOfType(box actual)
        check
            pass
            (sprintf "expected value to be instance of %s" expectedType.Name)
            (box expectedType)
            FailureId.notDeepEqual

    /// <summary>Asserts that the subject is an instance of <typeparamref name="TTarget"/>.</summary>
    member this.toBeInstanceOf<'TTarget>() : unit =
        this.toBeInstanceOfType(typeof<'TTarget>)

    /// <summary>Asserts that invoking the action raises any recoverable exception.</summary>
    member _.toThrow() : unit =
        let caught = invokeAndCapture ()
        check
            caught.IsSome
            "expected action to throw an exception, but it returned normally"
            null
            FailureId.noError

    /// <summary>Asserts that invoking the action raises an exception assignable to <typeparamref name="TException"/>.</summary>
    member _.toThrowType<'TException when 'TException :> exn>() : unit =
        match invokeAndCapture () with
        | None ->
            check
                false
                (sprintf "expected exception %s, none thrown" typeof<'TException>.Name)
                (box typeof<'TException>)
                FailureId.noError
        | Some ex ->
            let pass = ex :? 'TException
            check
                pass
                (sprintf "expected exception %s, got %s" typeof<'TException>.Name (ex.GetType().Name))
                (box typeof<'TException>)
                FailureId.wrongError

    /// <summary>Asserts that invoking the action raises an exception whose message contains <paramref name="expectedSubstring"/>.</summary>
    member _.toThrowMessage(expectedSubstring: string) : unit =
        if isNull expectedSubstring then
            raise (ArgumentNullException(nameof expectedSubstring))
        match invokeAndCapture () with
        | None ->
            check
                false
                (sprintf "expected exception containing %s, none thrown" (Suite.YamlQuote(expectedSubstring)))
                (box expectedSubstring)
                FailureId.noError
        | Some ex ->
            let msg = if isNull ex.Message then "" else ex.Message
            let pass = msg.Contains(expectedSubstring, StringComparison.Ordinal)
            check
                pass
                (sprintf "expected exception message containing %s, got %s" (Suite.YamlQuote(expectedSubstring)) (Suite.YamlQuote(msg)))
                (box expectedSubstring)
                FailureId.wrongError

/// <summary>Top-level entry points for Level 1 <see cref="Expectation{T}"/> chains.</summary>
[<AutoOpen>]
module ExpectHelpers =

    /// <summary>Starts a Level 1 assertion chain on <paramref name="actual"/>.</summary>
    let expect (actual: 'T) : Expectation<'T> = Expectation<'T>(actual, false)

    /// <summary>Starts a Level 1 assertion chain on a throwing action.</summary>
    let expectThrown (action: unit -> unit) : Expectation<unit -> unit> = Expectation<unit -> unit>(action, false)

/// <summary>Pipe-friendly Level 1 matcher functions (<c>expect x |&gt; Expect.toEqual y</c>).</summary>
[<RequireQualifiedAccess>]
module Expect =

    /// <summary>Inverts the next matcher in the pipe.</summary>
    let not_ (exp: Expectation<'T>) : Expectation<'T> = exp.not_

    /// <summary>Value identity with canonical IEEE-754 float/double bit equality.</summary>
    let toBe (expected: 'T) (exp: Expectation<'T>) : unit = exp.toBe(expected)

    /// <summary>Reference identity.</summary>
    let toBeSameAs (expected: obj) (exp: Expectation<'T>) : unit = exp.toBeSameAs(expected)

    /// <summary>TF01 deep equality via <see cref="Tfv.fromObj"/>.</summary>
    let toEqual (expected: obj) (exp: Expectation<'T>) : unit = exp.toEqual(expected)

    /// <summary>TF01 deep equality against an explicit <see cref="TfvValue"/>.</summary>
    let toDeepEqual (expected: TfvValue) (exp: Expectation<'T>) : unit = exp.toDeepEqual(expected)

    /// <summary>Asserts <c>true</c>.</summary>
    let toBeTrue (exp: Expectation<bool>) : unit = exp.toBeTrue()

    /// <summary>Asserts <c>false</c>.</summary>
    let toBeFalse (exp: Expectation<bool>) : unit = exp.toBeFalse()

    /// <summary>Asserts <c>null</c>.</summary>
    let toBeNull (exp: Expectation<'T>) : unit = exp.toBeNull()

    /// <summary>Asserts not <c>null</c>.</summary>
    let toBeNotNull (exp: Expectation<'T>) : unit = exp.toBeNotNull()

    /// <summary>Asserts <c>Some _</c>.</summary>
    let toBeSome (exp: Expectation<'T option>) : unit = exp.toBeSome()

    /// <summary>Asserts <c>None</c>.</summary>
    let toBeNone (exp: Expectation<'T option>) : unit = exp.toBeNone()

    /// <summary>Asserts floating-point <c>NaN</c>.</summary>
    let toBeNaN (exp: Expectation<'T>) : unit = exp.toBeNaN()

    /// <summary>Asserts <c>actual &gt; expected</c>.</summary>
    let toBeGreaterThan (expected: 'T) (exp: Expectation<'T>) : unit = exp.toBeGreaterThan(expected)

    /// <summary>Asserts <c>actual &gt;= expected</c>.</summary>
    let toBeGreaterThanOrEqual (expected: 'T) (exp: Expectation<'T>) : unit = exp.toBeGreaterThanOrEqual(expected)

    /// <summary>Asserts <c>actual &lt; expected</c>.</summary>
    let toBeLessThan (expected: 'T) (exp: Expectation<'T>) : unit = exp.toBeLessThan(expected)

    /// <summary>Asserts <c>actual &lt;= expected</c>.</summary>
    let toBeLessThanOrEqual (expected: 'T) (exp: Expectation<'T>) : unit = exp.toBeLessThanOrEqual(expected)

    /// <summary>Asserts floating-point proximity within <c>10^(-precision) / 2</c>.</summary>
    let toBeCloseTo (expected: float) (precision: int) (exp: Expectation<'T>) : unit =
        exp.toBeCloseTo(expected, precision)

    /// <summary>Asserts substring, dictionary/Map key, <c>byte[]</c>, or sequence containment.</summary>
    let toContain (item: obj) (exp: Expectation<'T>) : unit = exp.toContain(item)

    /// <summary>Asserts length or count.</summary>
    let toHaveLength (expectedLength: int) (exp: Expectation<'T>) : unit = exp.toHaveLength(expectedLength)

    /// <summary>Asserts runtime type membership using <see cref="Type"/>.</summary>
    let toBeInstanceOfType (expectedType: Type) (exp: Expectation<'T>) : unit = exp.toBeInstanceOfType(expectedType)

    /// <summary>Asserts runtime type membership using generic type parameters.</summary>
    let toBeInstanceOf<'TTarget, 'T> (exp: Expectation<'T>) : unit = exp.toBeInstanceOf<'TTarget>()

    /// <summary>Asserts that the action raises any recoverable exception.</summary>
    let toThrow (exp: Expectation<unit -> unit>) : unit = exp.toThrow()

    /// <summary>Asserts that the action raises an exception assignable to <typeparamref name="TException"/>.</summary>
    let toThrowType<'TException when 'TException :> exn> (exp: Expectation<unit -> unit>) : unit =
        exp.toThrowType<'TException>()

    /// <summary>Asserts that the action raises an exception whose message contains <paramref name="expectedSubstring"/>.</summary>
    let toThrowMessage (expectedSubstring: string) (exp: Expectation<unit -> unit>) : unit =
        exp.toThrowMessage(expectedSubstring)
