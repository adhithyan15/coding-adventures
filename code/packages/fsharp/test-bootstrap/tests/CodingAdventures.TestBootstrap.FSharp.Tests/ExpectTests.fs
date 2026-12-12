/// Unit tests for Level 1 expect/expectThrown matchers (TF01m section 7).
module CodingAdventures.TestBootstrap.FSharp.Tests.ExpectTests

open System
open System.Collections.Generic
open CodingAdventures.TestBootstrap.FSharp.Tfv
open CodingAdventures.TestBootstrap.FSharp.L0
open Xunit

[<Fact>]
let ``identity, deep equality, and negation matchers work in pipe and fluent forms`` () =
    expect 42 |> Expect.toBe 42
    expect 42 |> Expect.not_ |> Expect.toBe 43
    expect(42).Not.toBe(43)

    expect -0.0 |> Expect.not_ |> Expect.toBe +0.0
    expect Double.NaN |> Expect.toBe Double.NaN
    expect -0.0f |> Expect.not_ |> Expect.toBe +0.0f
    expect Single.NaN |> Expect.toBe Single.NaN

    let objA = obj ()
    let objB = obj ()
    expect objA |> Expect.toBeSameAs objA
    expect objA |> Expect.not_ |> Expect.toBeSameAs objB

    expect [ box 1; box "hi"; box [| 1uy; 2uy |] ] |> Expect.toEqual [ box 1; box "hi"; box [| 1uy; 2uy |] ]
    expect (Map.ofList [ ("a", 1); ("b", 2) ]) |> Expect.toEqual (Map.ofList [ ("b", 2); ("a", 1) ])
    expect 5UL |> Expect.toDeepEqual (TfvValue.Int 5I)

    let ex = Assert.Throws<BootstrapAssertionError>(fun () -> expect 1 |> Expect.toBe 2)
    Assert.Equal(FailureId.notDeepEqual, ex.FailureId)
    Assert.Equal(box 1, ex.Actual)
    Assert.Equal(box 2, ex.Expected)
    Assert.Throws<BootstrapAssertionError>(fun () -> expect 1 |> Expect.not_ |> Expect.toBe 1) |> ignore
    Assert.Throws<BootstrapAssertionError>(fun () -> expect 1 |> Expect.toEqual 2) |> ignore
    Assert.Throws<BootstrapAssertionError>(fun () -> expect 1 |> Expect.toDeepEqual (TfvValue.Int 2I)) |> ignore

[<Fact>]
let ``boolean, null, option, NaN, instance, and comparison matchers work`` () =
    expect true |> Expect.toBeTrue
    expect false |> Expect.toBeFalse
    expect (null: string) |> Expect.toBeNull
    expect "x" |> Expect.toBeNotNull
    expect (Some 7) |> Expect.toBeSome
    expect (None: int option) |> Expect.toBeNone
    expect (None: int option) |> Expect.not_ |> Expect.toBeSome
    expect (Some 7) |> Expect.not_ |> Expect.toBeNone
    expect Double.NaN |> Expect.toBeNaN
    expect Single.NaN |> Expect.toBeNaN
    expect 1.0 |> Expect.not_ |> Expect.toBeNaN
    expect "abc" |> Expect.toBeInstanceOf<string, _>
    expect "abc" |> Expect.toBeInstanceOfType typeof<string>
    expect("abc").toBeInstanceOf<string>()
    expect "abc" |> Expect.not_ |> Expect.toBeInstanceOf<int, _>

    expect 5 |> Expect.toBeGreaterThan 4
    expect 5 |> Expect.toBeGreaterThanOrEqual 5
    expect 4 |> Expect.toBeLessThan 5
    expect 4 |> Expect.toBeLessThanOrEqual 4
    expect (0.1 + 0.2) |> Expect.toBeCloseTo 0.3 10
    expect(0.301f).toBeCloseTo(0.3)

    Assert.Throws<BootstrapAssertionError>(fun () -> expect false |> Expect.toBeTrue) |> ignore
    Assert.Throws<BootstrapAssertionError>(fun () -> expect true |> Expect.toBeFalse) |> ignore
    Assert.Throws<BootstrapAssertionError>(fun () -> expect "x" |> Expect.toBeNull) |> ignore
    Assert.Throws<BootstrapAssertionError>(fun () -> expect (null: string) |> Expect.toBeNotNull) |> ignore
    Assert.Throws<BootstrapAssertionError>(fun () -> expect (None: int option) |> Expect.toBeSome) |> ignore
    Assert.Throws<BootstrapAssertionError>(fun () -> expect (Some 1) |> Expect.toBeNone) |> ignore
    Assert.Throws<BootstrapAssertionError>(fun () -> expect("not-option").toBeNone()) |> ignore
    Assert.Throws<BootstrapAssertionError>(fun () -> expect("not-option").toBeSome()) |> ignore
    Assert.Throws<BootstrapAssertionError>(fun () -> expect("not-float").toBeCloseTo(1.0)) |> ignore
    Assert.Throws<BootstrapAssertionError>(fun () -> expect (obj ()) |> Expect.toBeGreaterThan (obj ())) |> ignore
    Assert.Throws<ArgumentNullException>(fun () -> expect "x" |> Expect.toBeInstanceOfType null) |> ignore

[<Fact>]
let ``containment, length, and throw matchers enforce closed failure IDs`` () =
    expect "hello world" |> Expect.toContain "world"
    expect "hello world" |> Expect.not_ |> Expect.toContain "mars"
    expect [ 10; 20; 30 ] |> Expect.toContain 20
    expect (Map.ofList [ ("k", 1) ]) |> Expect.toContain "k"
    expect [| 1uy; 2uy; 3uy |] |> Expect.toContain 2uy
    expect 123 |> Expect.not_ |> Expect.toContain 1

    expect "abc" |> Expect.toHaveLength 3
    expect [| 1; 2 |] |> Expect.toHaveLength 2
    expect (ResizeArray([ 1; 2; 3; 4 ])) |> Expect.toHaveLength 4
    expect (seq { 1..5 }) |> Expect.toHaveLength 5
    Assert.Throws<BootstrapAssertionError>(fun () -> expect 123 |> Expect.toHaveLength 1) |> ignore

    expectThrown (fun () -> raise (InvalidOperationException("bad state"))) |> Expect.toThrow
    expectThrown (fun () -> raise (InvalidOperationException("bad state"))) |> Expect.toThrowType<InvalidOperationException>
    expectThrown (fun () -> raise (InvalidOperationException("bad state"))) |> Expect.toThrowMessage "bad state"
    expect(Action(fun () -> raise (InvalidOperationException("ok")))).toThrow()

    expectThrown (fun () -> ()) |> Expect.not_ |> Expect.toThrow
    expectThrown (fun () -> ()) |> Expect.not_ |> Expect.toThrowType<InvalidOperationException>
    expectThrown (fun () -> ()) |> Expect.not_ |> Expect.toThrowMessage "anything"

    let noThrow = Assert.Throws<BootstrapAssertionError>(fun () -> expectThrown (fun () -> ()) |> Expect.toThrow)
    Assert.Equal(FailureId.noError, noThrow.FailureId)

    let noThrowTyped = Assert.Throws<BootstrapAssertionError>(fun () -> expectThrown (fun () -> ()) |> Expect.toThrowType<InvalidOperationException>)
    Assert.Equal(FailureId.noError, noThrowTyped.FailureId)

    let wrongTyped =
        Assert.Throws<BootstrapAssertionError>(fun () ->
            expectThrown (fun () -> raise (ArgumentException("x"))) |> Expect.toThrowType<InvalidOperationException>)
    Assert.Equal(FailureId.wrongError, wrongTyped.FailureId)

    let noThrowMsg = Assert.Throws<BootstrapAssertionError>(fun () -> expectThrown (fun () -> ()) |> Expect.toThrowMessage "x")
    Assert.Equal(FailureId.noError, noThrowMsg.FailureId)

    let wrongMsg =
        Assert.Throws<BootstrapAssertionError>(fun () ->
            expectThrown (fun () -> raise (ArgumentException("abc"))) |> Expect.toThrowMessage "xyz")
    Assert.Equal(FailureId.wrongError, wrongMsg.FailureId)

    Assert.Throws<BootstrapAssertionError>(fun () -> expect(123).toThrow()) |> ignore
    Assert.Throws<ArgumentNullException>(fun () -> expectThrown (fun () -> ()) |> Expect.toThrowMessage null) |> ignore
    Assert.Throws<OutOfMemoryException>(fun () -> expectThrown (fun () -> raise (OutOfMemoryException())) |> Expect.toThrow) |> ignore
