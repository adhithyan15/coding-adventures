# Chapter 5: How C# and F# Compile to IL

Chapter 3 treated a method body as bytes. This chapter asks where those bytes
come from. A coverage tool reports on **source lines**, but it instruments
**IL**. Between the two sits a compiler that invents types and methods,
duplicates and reorders code, adds branches the programmer never wrote, and
sometimes turns one source line into a whole class. If the tool cannot see
through that scaffolding, it reports nonsense: lines marked unhit that ran,
"uncovered branches" that are compiler bookkeeping, async methods that look
like they never executed.

An analogy: the compiler is a translator who also does stagecraft. The
playwright wrote one line, "the hero crosses the river". The production
builds a boat, a dock, a rope and a stagehand who pulls the rope. A critic
counting "what the audience saw" must credit the *line*, not the rope. The
cue sheet that maps rope to line is the PDB's **sequence points**.

```text
source line ──(compiler)──► IL in a method you can name, or in one you can't
     ▲                                     │
     └──── sequence points (PDB) ◄─────────┘
           "IL offset 0x69 of <FetchAsync>d__10::MoveNext is Ch5.cs line 23"
```

This chapter compiles one feature at a time, shows the real IL and generated
members, and answers three questions for each:

1. **Probe:** where should a line probe go?
2. **Attribution:** which generated code should be excluded, and which should
   be credited back to the user's line?
3. **Traps:** what will break a rewriter or mislead a report?

## 0. The lab and the one rule

Everything here was compiled with the .NET 9 SDK (9.0.118) in both `Debug`
and `Release`, with portable PDBs. The dumps come from a small
`System.Reflection.Metadata` tool that prints, for each method: its attributes,
header, IL, EH clauses, and the sequence point attached to each IL offset. The
C# source is `Samples/Ch5.cs`; the F# source is `FsSamples/Lib.fs`. The line
numbers in every dump are the real ones, and the listings below keep them.

Read this section first. It explains everything else.

> **The rule: probe at visible sequence points, and attribute by the sequence
> point's document and line, not by the method's name, type or attributes.**
> A method with no visible sequence points produces no lines and gets no
> probes.

A sequence point is a PDB record: (IL offset, document, start line/column, end
line/column). It says "from this IL offset on, the code belongs to this source
span", until the next sequence point. A **hidden** sequence point says "from
here on, the code belongs to *no* line". The traditional Windows PDB encoding
uses the magic line number `0xFEEFEE` (16707566). In a portable PDB it is
stored as a zero line/column delta, and SRM reports it as
`SequencePoint.HiddenLine == 0xFEEFEE`, with `IsHidden == true`. Compilers emit
hidden sequence points so that a debugger stepping through, or a coverage tool
attributing lines, does not credit compiler glue to whatever line came before.

Why does this rule beat "skip `[CompilerGenerated]`"? Because, as the rest of
this chapter shows:

- user code lives inside `[CompilerGenerated]` *types* (async, iterators,
  lambdas) and even inside `[CompilerGenerated]` *methods* (C# local
  functions);
- F# closures and module initializers carry **no** such attribute;
- compiler-synthesized members (record `Equals`, union `CompareTo`) carry no
  visible sequence points, whatever their attributes.

Attributes are still useful, but for linking generated code back to user
methods (`[AsyncStateMachine]`, `[IteratorStateMachine]`) and for honouring
explicit opt-outs (`[ExcludeFromCodeCoverage]`), not for deciding what code
is.

### 0.1 Release is not Debug

Coverage usually runs on Debug builds, but users also measure Release builds,
and the IL differs in ways that matter to a rewriter:

| Aspect | Debug | Release |
| --- | --- | --- |
| `nop` at `{`, with its own sequence point | yes (C# `SumTo` starts `00 // line 19`) | no |
| Locals for every temporary; `stloc`/`ldloc` round trips | yes (`SumTo` loop condition goes through `clt; stloc.2; ldloc.2; brtrue.s`) | no (`blt.s` directly) |
| **Stack empty at every sequence point** | in practice, yes | **no**. `Shapes.Hidden`'s `return b;` sequence point is at `ret` with depth 1 (chapter 3, §7.8) |
| C# async state machine | `class` (has a `.ctor`, so Edit-and-Continue can patch it) | **`struct`** (no `.ctor`; the kickoff method fills in a local through `ldloca.s` and `stfld`) |
| C# async kickoff attributes | `[AsyncStateMachine, DebuggerStepThrough]` | `[AsyncStateMachine]` |
| F# `tail.` prefix | **never** (SDK default `Tailcalls=false`) | yes: 21 sites in `FsSamples.dll` |

The F# defaults come from the SDK's `Microsoft.FSharp.NetSdk.props`: under
`Debug`, `<Tailcalls>false</Tailcalls>`; under `Release`,
`<Tailcalls>true</Tailcalls>`.

## 1. C# features

### 1.1 Auto-properties and expression-bodied members

```csharp
16  public int Count { get; set; }
17  public string Label { get; init; } = "none";
18  public int Doubled => Count * 2;
```

```text
Shapes::get_Count   [CompilerGenerated]   tiny 1E: 02 7B 05 00 00 04 2A
  IL_0000: ldarg.0                        // line 16:24-16:28   ("get;")
  IL_0001: ldfld <Count>k__BackingField
  IL_0006: ret
Shapes::set_Label   [CompilerGenerated]   02 03 7D 06 00 00 04 2A   // line 17:32-17:37 ("init;")
Shapes::get_Doubled (no attributes)       02 28 1E 00 00 06 18 5A 2A // line 18:27-18:36 ("Count * 2")
Shapes::.ctor                             02 72 E1 00 00 70 7D 06 00 00 04 02 28 24 00 00 0A 2A
  IL_0000: ldarg.0                        // line 17:42-17:48   (= "none", the initializer)
  ...      call Object::.ctor; ret
```

- **Probe:** at the accessor's single sequence point. An expression-bodied
  member is an ordinary method whose only sequence point covers the expression.
- **Attribution:** auto-accessors are `[CompilerGenerated]` but have a visible
  sequence point (on `get;`/`set;`/`init;`). Whether to count them is a
  **policy decision**. Coverlet's `SkipAutoProps` option exists for exactly
  this case. The implicit constructor's line is the *field initializer's*
  line, not the class header's.
- **Traps:** a filter that drops `[CompilerGenerated]` methods silently removes
  the auto-property accessors (maybe wanted) and, as §1.4 shows, local
  functions (certainly not wanted).

### 1.2 Records

```csharp
12  public record Point(int X, int Y);
```

One line of source produces 16 methods:

| Member | Attribute | Visible sequence points |
| --- | --- | --- |
| `.ctor(int X, int Y)` (primary) | none | hidden at 0 (field stores), then line 12:15-34 at the base call (`IL_000E: ldarg.0; call Object::.ctor`) |
| `get_X`, `set_X`, `get_Y`, `set_Y` (`init`) | `[CompilerGenerated]` | line 12:21-26 (`int X`) / 12:28-33 |
| `.ctor(Point)` (copy constructor, `protected`) | `[CompilerGenerated]` | hidden at 0, then line 12:15-20 **on the final `ret`** |
| `get_EqualityContract`, `ToString`, `PrintMembers`, `GetHashCode`, `Equals(object)`, `Equals(Point)`, `op_Equality`, `op_Inequality`, `<Clone>$`, `Deconstruct` | `[CompilerGenerated]` | **none** |

```text
Point::Equals(Point)  fat, 77 bytes, no sequence points at all
  IL_0000: 02 03 2E 47      ldarg.0; ldarg.1; beq.s IL_004B         reference-equal → true
  IL_0004: 03 2C 42         ldarg.1; brfalse.s IL_0049              null → false
  IL_0007: ...              EqualityContract == other.EqualityContract
  IL_001A: ...              EqualityComparer<int>.Default.Equals(X, other.X)
  ...
```

- **Probe:** primary constructor and the positional properties, at their
  sequence points. The synthesized members have none, so the rule gives them no
  probes. That is right: the user cannot write a test that "covers" a compiler's
  `Equals`.
- **Attribution:** everything maps to line 12. A line-level report should show
  line 12 as hit when the constructor ran, even if `with` (the copy
  constructor) was never used.
- **Traps:** the copy constructor's only visible sequence point is at its `ret`.
  A tool that reports sequence points rather than lines will show a phantom
  "partially covered" record header. The `Equals` branches (`beq.s`,
  `brfalse.s`…) are real IL branches with no source. A branch-coverage tool
  must exclude methods without visible sequence points from branch counts too.

### 1.3 Lambdas and closures

```csharp
43  public static Func<int, int> Adder(int k)
44  {
45      return x => x + k;
46  }
48  public static int StaticLambda(int[] xs) => xs.Count(x => x > 3);
```

A capturing lambda produces a **display class**. A non-capturing one goes into
a per-type singleton `<>c` and is **cached** in a static field:

```text
Shapes::Adder (tiny 62)
  IL_0000: 73 34 00 00 06  newobj <>c__DisplayClass12_0::.ctor   // hidden
  IL_0005: 25              dup
  IL_0006: 02              ldarg.0
  IL_0007: 7D 09 00 00 04  stfld  <>c__DisplayClass12_0::k        (the captured k)
  IL_000C: FE 06 35 00 00 06  ldftn <>c__DisplayClass12_0::<Adder>b__0   // line 45:9-45:27
  IL_0012: 73 33 00 00 0A  newobj Func<int,int>::.ctor
  IL_0017: 2A              ret

<>c__DisplayClass12_0  [CompilerGenerated] (a class)
  <Adder>b__0: 03 02 7B 09 00 00 04 58 2A   ldarg.1; ldarg.0; ldfld k; add; ret   // line 45:21-45:26

Shapes::StaticLambda (tiny 9A, 38 bytes)
  IL_0000: 02              ldarg.0                                // line 48:49-48:69
  IL_0001: 7E 08 00 00 04  ldsfld <>c::<>9__13_0                  (cached delegate)
  IL_0006: 25 2D 17        dup; brtrue.s IL_0020                  ← a branch you didn't write
  IL_0009: 26              pop
  IL_000A: 7E 07 00 00 04  ldsfld <>c::<>9                         (the singleton)
  IL_000F: FE 06 33 00 00 06  ldftn <>c::<StaticLambda>b__13_0
  IL_0015: 73 34 00 00 0A  newobj Func<int,bool>::.ctor
  IL_001A: 25 80 08 00 00 04  dup; stsfld <>c::<>9__13_0
  IL_0020: 28 02 00 00 2B  call Enumerable::Count<int>   (MethodSpec token)
<>c::<StaticLambda>b__13_0: 03 19 FE 02 2A   ldarg.1; ldc.i4.3; cgt; ret        // line 48:63-48:68
```

- **Probe:** in the lambda's own method (`<Adder>b__0`, at line 45:21), and at
  the enclosing method's sequence points. Line 45 has two spans: the `return`
  statement in `Adder` and the lambda body. A line hit by either counts.
- **Attribution:** the display class and `<>c` are `[CompilerGenerated]` types,
  but their lambda methods hold user code with visible sequence points. Credit
  those lines; do not exclude by type attribute.
- **Traps:** (a) The delegate-cache `brtrue.s` in `StaticLambda` produces a
  "branch" that is taken on every call except the first. Branch coverage that
  counts IL branches inside a visible sequence point's range will report a
  half-covered branch on line 48 that the user cannot fix. Filter known
  compiler patterns, or count only branches between distinct sequence points.
  (b) `[ExcludeFromCodeCoverage]` on `Adder` would not be copied to
  `<Adder>b__0`. The tool must propagate the exclusion through the name
  (`<Adder>`) or the containing display class. (c) Display-class and lambda
  ordinals (`12_0`, `13_0`) are method and lambda ordinals inside the type.
  They change when unrelated code is edited, so never use them as stable ids.

### 1.4 Local functions

```csharp
50  public static int UsesLocal(int n)
51  {
52      int bump = 10;
53      return Helper(n) + Helper(n + 1);
54      int Helper(int v) => v + bump;
55  }
```

```text
Shapes::UsesLocal (fat; local 0 is a struct <>c__DisplayClass14_0)
  IL_0000: 12 00 1F 0A 7D 0A 00 00 04   ldloca.s 0; ldc.i4.s 10; stfld bump   // line 52
  IL_0009: 02 12 00 28 30 00 00 06      ldarg.0; ldloca.s 0; call <UsesLocal>g__Helper|14_0   // line 53
  ...
Shapes::<UsesLocal>g__Helper|14_0   [CompilerGenerated]   (static; a 'ref' struct parameter)
  02 03 7B 0A 00 00 04 58 2A           ldarg.0; ldarg.1; ldfld bump; add; ret   // line 54:30-54:38
<>c__DisplayClass14_0: a struct with no methods at all
```

- **Probe:** inside `g__Helper|14_0` at line 54.
- **Attribution:** this is the clearest counter-example to attribute
  filtering: **the method itself** is `[CompilerGenerated]`, yet it is entirely
  user code. Captured variables live in a *struct* passed by `ref`, so no
  allocation happens and the closure has no `.ctor` to instrument.
- **Traps:** a local function that is never called shows up as an unhit line,
  which is correct. A local function captured by a delegate becomes a display
  *class* instead. The name (`<UsesLocal>g__Helper|14_0`) contains the
  enclosing method, for exclusion propagation.

### 1.5 Iterators

```csharp
36  public static IEnumerable<int> Evens(int n)
37  {
38      for (int i = 0; i < n; i++)
39          if (i % 2 == 0)
40              yield return i;
41  }
```

```text
Shapes::Evens   [IteratorStateMachine(typeof(<Evens>d__11))]   tiny, NO sequence points
  1F FE 73 36 00 00 06 25 02 7D 0F 00 00 04 2A
  ldc.i4.s -2; newobj <Evens>d__11::.ctor(int state); dup; ldarg.0; stfld <>3__n; ret

<Evens>d__11  [CompilerGenerated]  : IEnumerable<int>, IEnumerator<int>, IDisposable …
  .ctor, Dispose, get_Current ×2, Reset, GetEnumerator ×2   all [DebuggerHidden], no sequence points
  MoveNext (fat, 102 bytes):
  IL_0000: 02 7B 0B 00 00 04 0A   ldarg.0; ldfld <>1__state; stloc.0       // hidden
  IL_0007: 06 2C 06               ldloc.0; brfalse.s IL_0010               state 0: first call
  IL_000A: 06 17 2E 31            ldloc.0; ldc.i4.1; beq.s IL_003F         state 1: resume after yield
  IL_000E: 16 2A                  ldc.i4.0; ret                            any other state: done
  IL_0010: … <>1__state = -1
  IL_0017: 02 16 7D 10 00 00 04   i = 0                                    // line 38:14-38:23
  IL_001E: 2B 36                  br.s IL_0056                             // hidden
  IL_0020: … i % 2; brtrue.s IL_0046                                       // line 39
  IL_002A: … <>2__current = i; <>1__state = 1; ldc.i4.1; ret                // line 40  (the yield)
  IL_003F: … <>1__state = -1                                               // hidden (resume point)
  IL_0046: … i++                                                           // line 38:32-38:35
  IL_0056: … i < n; blt.s IL_0020                                          // line 38:25-38:30
  IL_0064: 16 2A                  ldc.i4.0; ret                            // line 41 (closing brace)
```

- **Probe:** only in `MoveNext`, at its visible sequence points. The kickoff
  method `Evens` has none in Debug or Release. Calling `Evens(10)` without
  enumerating runs no user line, which is exactly C#'s deferred-execution
  semantics, and the report should show it.
- **Attribution:** link the kickoff method to its state machine through
  `[IteratorStateMachine(typeof(<Evens>d__11))]` (`[AsyncStateMachine]` for
  async). Use that link to propagate `[ExcludeFromCodeCoverage]` from the user
  method to the generated type, and to show "method `Evens`" in reports instead
  of `MoveNext`.
- **Traps:** with a `foreach` (or `using`) inside the iterator, `MoveNext` gets
  a **fault** clause. `Faults.dll`'s `<Doubled>d__0::MoveNext` has `try
  [0x00,0x7A) fault [0x7A,0x81)` (chapter 3, §5.4). A rewriter whose EH code
  only knows catch/finally/filter breaks on the first iterator it meets.

### 1.6 Async methods

```csharp
20  public static async Task<int> FetchAsync(int x)
21  {
22      await Task.Delay(1);
23      if (x > 0)
24          return x * 2;
25      try
26      {
27          await Task.Yield();
28          return -x;
29      }
30      catch (InvalidOperationException)
31      {
32          return 0;
33      }
34  }
```

The kickoff method (Release) has no sequence points. It initializes a *struct*
state machine in a local and starts it:

```text
Shapes::FetchAsync  [AsyncStateMachine(typeof(<FetchAsync>d__10))]   fat, 55 bytes
  ldloca.s 0; call AsyncTaskMethodBuilder<int>::Create(); stfld <>t__builder
  ldloca.s 0; ldarg.0; stfld x
  ldloca.s 0; ldc.i4.m1; stfld <>1__state
  ldloca.s 0; ldflda <>t__builder; ldloca.s 0; call Start<<FetchAsync>d__10>(ref)
  ldloca.s 0; ldflda <>t__builder; call get_Task; ret
```

`MoveNext` (Release, 285 bytes, 3 bytes of padding, then a small EH table of
two clauses):

```text
EH Catch InvalidOperationException: try [0x0081,0x00EA) handler [0x00EA,0x00EF)   ← the user's
EH Catch System.Exception:          try [0x0007,0x00EF) handler [0x00EF,0x0108)   ← compiler's catch-all

IL_0000: ldarg.0; ldfld <>1__state; stloc.0                       // hidden
IL_0007: ldloc.0; brfalse.s IL_0046        state 0 → resume after 1st await   (inside the outer try)
IL_000A: ldloc.0; ldc.i4.1; beq.s IL_0080  state 1 → re-enter the inner try
IL_000E: ldc.i4.1; call Task::Delay; callvirt GetAwaiter; stloc.2   // line 22
IL_001A: ldloca.s 2; call get_IsCompleted; brtrue.s IL_0062         // hidden
IL_0023: … state = 0; save awaiter; AwaitUnsafeOnCompleted(ref awaiter, ref this)
IL_0041: DD D6 00 00 00   leave IL_011C                             suspend: return to caller
IL_0046: … reload awaiter; state = -1                               resume path
IL_0062: ldloca.s 2; call TaskAwaiter::GetResult
IL_0069: ldarg.0; ldfld x; ldc.i4.0; ble.s IL_0080                  // line 23
IL_0072: … x * 2; stloc.1; leave IL_0108                            // line 24
IL_0080: 00               nop                                       // hidden  ← target just before the inner try
IL_0081: ldloc.0; ldc.i4.1; beq.s IL_00BD                           // hidden  (inner try's first instruction)
IL_0085: call Task::Yield; … GetAwaiter                             // line 27
IL_0094: … get_IsCompleted; brtrue.s IL_00D9                        // hidden
IL_009D: … state = 1; AwaitUnsafeOnCompleted; leave.s IL_011C       suspend from inside the inner try
IL_00BD: … resume: reload awaiter; state = -1
IL_00D9: call YieldAwaiter::GetResult
IL_00E0: ldarg.0; ldfld x; neg; stloc.1; leave.s IL_0108            // line 28
IL_00EA: pop                                                        // line 30 (catch)
IL_00EB: ldc.i4.0; stloc.1; leave.s IL_0108                         // line 32
IL_00EF: stloc.s 5; state = -2; builder.SetException(e); leave.s IL_011C   // hidden
IL_0108: ldarg.0; ldc.i4.s -2; stfld <>1__state                     // line 34 (closing brace)
IL_0110: ldarg.0; ldflda <>t__builder; ldloc.1; call SetResult      // hidden
IL_011C: ret
```

How the shape follows from the EH rules of chapter 3:

- **Resumption into a `try` must go through the try's first instruction**
  (rule R3), so resuming at the `await Task.Yield()` happens in two steps.
  First a branch to `IL_0080`, a `nop` placed just before the inner try. Then
  a second dispatch (`IL_0081: ldloc.0; ldc.i4.1; beq.s IL_00BD`), which *is*
  the try's first instruction. Nested `try`s produce one such trampoline per
  level.
- **Every `return` inside the body is a `leave`** to the shared epilogue at
  `IL_0108`, because the whole body is inside the compiler's catch-all.
- **The catch-all sends exceptions to the `Task`** (`SetException`) instead of
  letting them propagate.

For coverage:

- **Probe:** at MoveNext's visible sequence points (lines 22, 23, 24, 27, 28,
  30, 32, 34). Chapter 3 §7.6 did exactly this. The result ran correctly and
  counted line 22 ×2, 23 ×2, 24 ×1, 27 ×1, 28 ×1, 30 ×0, 32 ×0 and 34 ×2 for
  `FetchAsync(3)` plus `FetchAsync(-4)`. Each probe counts *executions of the
  line*, not entries to `MoveNext`. When `Task.Delay(1)` suspends, `MoveNext`
  runs again later, enters at `IL_0046`, and skips line 22's probe, which is
  right.
- **Attribution:** credit `MoveNext` lines to `FetchAsync` (via
  `[AsyncStateMachine]`). Report nothing for `SetStateMachine` (it is
  `[DebuggerHidden]` with no sequence points) or for the kickoff method.
- **Traps:**
  1. `beq.s IL_0080` at `IL_000C` has displacement +114, so two probes widen it
     (chapter 3 §7.6). Async bodies are *full* of long-distance state-dispatch
     branches.
  2. The outer clause's try grows with every probe. The small EH format breaks
     at 255 bytes, so expect to emit fat tables for async methods.
  3. **Probes execute inside the compiler's catch-all.** A probe that throws
     (null `Hits`, out-of-range id) does not crash anything. It *faults the
     user's `Task`*. Probe code must be infallible.
  4. Debug MoveNext adds a sequence point for the opening brace (line 21) and
     `nop`s. It is 321 bytes, and its EH table is *already* fat before any
     rewriting (the outer try is 266 bytes). The state machine is then a class, and the dispatch differs, so do
     not hard-code shapes.
  5. Branch coverage: `get_IsCompleted; brtrue.s` after every `await` is a
     compiler branch (synchronous versus asynchronous completion). Its
     "uncovered" side depends on timing, not on the user's tests. Exclude such
     branches, for example any branch whose condition is computed in a hidden
     sequence-point range.

### 1.7 Pattern matching and switch expressions

```csharp
57  public static string Describe(object o) => o switch
58  {
59      int i when i > 100 => "big int",
60      int i => "int " + i,
61      string { Length: 0 } => "empty string",
62      string s => "string " + s,
63      Point(0, 0) => "origin",
64      Point { X: var px } => "point x=" + px,
65      null => "null",
66      _ => "other",
67  };
```

Roslyn builds a **decision DAG**, a graph of type tests and value tests that
share work between arms, and emits it before any arm's result:

```text
IL_0000: ldarg.0; stloc.s 5                         // line 57:48-67:6 (the whole expression)
IL_0003: isinst Int32; brfalse.s IL_0016 …          (no sequence point: still the whole-expression span)
IL_0014: br.s IL_005B                               // hidden
IL_0016: isinst String; stloc.2; ldloc.2; brfalse.s IL_002B
IL_0021: ldloc.2; callvirt get_Length
IL_0027: brfalse.s IL_0080                         // hidden
IL_002B: isinst Point; …; callvirt Point::Deconstruct(out x, out y)   ← calls synthesized record code
IL_0043: ldloc.s 7; brtrue.s IL_004B; ldloc.s 8; brfalse.s IL_0098   // hidden  (X==0 && Y==0)
IL_004B: ldloc.s 6; callvirt get_X; stloc.3; br.s IL_00A1            ("Point { X: var px }")
IL_0055: ldloc.s 5; brfalse.s IL_00B6; br.s IL_00BF                  (null / discard)
IL_005B: ldloc.0; ldc.i4.s 100; ble.s IL_0069        // line 59:15-59:27   (the guard "when i > 100")
IL_0060: ldstr "big int"; stloc.s 4; br.s IL_00C6    // line 59:31-59:40
IL_0069: ldloc.0; stloc.1                            // hidden   (re-bind i for the next arm)
IL_006B: ldstr "int "; … Concat                      // line 60:18-60:28
IL_0080: ldstr "empty string" …                      // line 61:33-61:47
…
IL_00C6: ldloc.s 4; ret                              // hidden  (shared exit)
```

- **Probe:** at each arm's result sequence point (59:31, 60:18, …) and at each
  guard (59:15). One probe at `IL_0000` covers the whole-expression span. The
  DAG nodes get no probes.
- **Attribution:** DAG tests belong to "the switch", not to any one arm. Since
  they run under the whole-expression span or under hidden spans, a line-based
  report credits them to line 57.
- **Traps:** the DAG has more IL branches than the source has arms, and in a
  different order. `Point(0, 0)` becomes two independent tests on the
  `Deconstruct` results, and the type tests run in an order the compiler
  chooses. Counting IL branches as "branch coverage" gives numbers that do not
  correspond to the arms. Arm-level coverage (was the sequence point of arm *k*
  hit?) is what users understand. The Release DAG for this method needed
  **two rounds of branch widening** with 10-byte probes (chapter 3, §7.5). After
  the first round, one `brfalse.s` sat at exactly +127.

### 1.8 `using`, `lock` and `foreach`

```csharp
69  public static int UsingLockForeach(string path, object gate, List<int> items)
70  {
71      int total = 0;
72      using (var r = new StringReader(path))
73      {
74          total += r.Read();
75      }
76      lock (gate)
77      {
78          total++;
79      }
80      foreach (var it in items)
81      {
82          total += it;
83      }
84      return total;
85  }
```

All three lower to `try`/`finally`. The EH table has three finally clauses in a
small table of 40 bytes:

```text
01 28 00 00 | 02 00 09 00 0B 14 00 0A 00000000   finally: try [0x09,0x14) handler [0x14,0x1E)   using
            | 02 00 22 00 0E 30 00 0A 00000000   finally: try [0x22,0x30) handler [0x30,0x3A)   lock
            | 02 00 42 00 1B 5D 00 0E 00000000   finally: try [0x42,0x5D) handler [0x5D,0x6B)   foreach

using:   IL_0002 newobj StringReader; stloc.1          // line 72:16-72:46
         IL_0009 … r.Read() …                          // line 74
         IL_0012 DE 0A  leave.s IL_001E                // line 75:9-75:10   ("}" is a sequence point ON the leave)
         IL_0014 ldloc.1; brfalse.s; ldloc.1; callvirt IDisposable::Dispose   // hidden
         IL_001D DC     endfinally                     // hidden
lock:    IL_001E ldarg.1; stloc.2; ldc.i4.0; stloc.3    // line 76:9-76:20
         IL_0022 ldloc.2; ldloca.s 3; call Monitor::Enter(object, ref bool)   (the try starts *before* Enter)
         IL_002A total++                               // line 78
         IL_002E leave.s                               // line 79 ("}")
         IL_0030 ldloc.3; brfalse.s; ldloc.2; call Monitor::Exit; endfinally   // hidden
foreach: IL_003A ldarg.2; callvirt List<int>::GetEnumerator; stloc.s 4      // line 80:28-80:33 ("items")
         IL_0042 br.s IL_0052                          // hidden
         IL_0044 ldloca.s 4; call get_Current          // line 80:18-80:24 ("var it")
         IL_004D total += it                           // line 82
         IL_0052 ldloca.s 4; call MoveNext; brtrue.s IL_0044   // line 80:25-80:27 ("in")
         IL_005B leave.s
         IL_005D ldloca.s 4; constrained. List`1/Enumerator<int>; callvirt IDisposable::Dispose; endfinally  // hidden
```

- **Probe:** at the visible points. One `foreach` line has **three** sequence
  points (`items`, `var it`, `in`), and the closing braces of `using` and
  `lock` blocks have one each, *on the `leave.s` inside the try*. Inserting a
  probe there puts it inside the protected region, before the `leave`. That is
  correct: rule R3 is satisfied because the probe falls through into the
  `leave`.
- **Attribution:** the `finally` bodies are hidden. They are compiler glue and
  get no probe.
- **Traps:** (a) `constrained.` + `callvirt` inside the `foreach` finally is a
  prefix pair. Never split it (the rewriter must not even consider that site,
  and it has no visible sequence point anyway). (b) A `lock`'s try begins
  *before* `Monitor.Enter`, and the finally checks the `lockTaken` flag. A probe
  placed at line 76's sequence point lands *before* the try (`IL_001E`), which
  is fine. (c) Each `foreach` iteration hits line 80 twice (`var it` and `in`),
  so per-sequence-point hit counts for a "line" are not iteration counts.

### 1.9 `stackalloc` and `Span<T>`

```csharp
87  public static unsafe int StackSum(int n)
88  {
89      Span<int> buf = stackalloc int[16];
```

```text
header 13 30 03 00 58 00 00 00 09 00 00 11     InitLocals set → localloc memory is zeroed
IL_0000: 1F 40 E0 FE 0F           ldc.i4.s 64; conv.u; localloc       // line 89
IL_0005: 1F 10 73 3F 00 00 0A 0A  ldc.i4.s 16; newobj Span<int>(void*, int); stloc.0
IL_0011: ldloca.s 0; ldloc.2; call Span<int>::get_Item; …; stind.i4     // line 91  (buf[i] = …)
```

- **Probe:** ordinary.
- **Traps:** (a) **InitLocals controls `localloc` zeroing.** `[SkipLocalsInit]`
  clears the header flag. A rewriter that rewrites headers must copy the bit
  exactly, and when converting tiny to fat it must leave the flag clear (tiny
  never zeroes). (b) ILVerify reports `localloc` as `Unverifiable` before and
  after rewriting. Baseline your verifier output, or every `stackalloc` looks
  like a regression. (c) Never add a probe that *stores a pointer to the stack*
  or uses `localloc` itself: `localloc` is illegal inside handlers and in
  filters.

### 1.10 `checked`

```csharp
98  public static int CheckedAdd(int a, int b) => checked(a + b);
```

```text
02 03 D6 2A      ldarg.0; ldarg.1; add.ovf; ret      // line 98:51-98:65
```

`checked` is not a scope in IL. Each arithmetic instruction carries its own
overflow behaviour (`add` `58` versus `add.ovf` `D6`, `conv.i4` versus
`conv.ovf.i4`).

- **Traps:** a counting probe must use plain `add` (or `Interlocked`). An
  `add.ovf` counter would throw `OverflowException` *inside user code* after
  2³¹ hits. A plain `add` wraps silently. Saturate or use 64-bit counters if
  counts are reported.

### 1.11 `#line hidden`

```csharp
100  public static int Hidden(int a)
101  {
102      int b = a + 1;
103  #line hidden
104      b = b * 2;
105  #line default
106      return b;
107  }
```

```text
Release (tiny 1A):
IL_0000: 02 17 58   ldarg.0; ldc.i4.1; add      // line 102:9-102:23
IL_0003: 18 5A      ldc.i4.2; mul               // hidden (0xFEEFEE)
IL_0005: 2A         ret                         // line 106:9-106:18   ← stack depth 1 here
Debug (fat):
IL_0000: 00                    nop               // line 101
IL_0001: 02 17 58 0A           …; stloc.0        // line 102
IL_0005: 06 18 5A 0A           ldloc.0; ldc.i4.2; mul; stloc.0     // hidden
IL_0009: 06 0B 2B 00           ldloc.0; stloc.1; br.s IL_000D      // line 106
IL_000D: 07 2A                 ldloc.1; ret      // line 107
```

- **Probe:** none for the hidden range. Line 104's code runs, but the author
  asked that it belong to no line. Generated code from tools (Razor, source
  generators, `#line` directives in T4 output) uses the same mechanism.
- **Traps:** in Release, the sequence point for `return b;` is on `ret` with
  one value already on the stack, so the probe must be stack-neutral and
  MaxStack must grow by its depth (chapter 3 §7.8). Note also that
  `#line`-mapped code can point at a *different document* (`#line 200
  "Other.cshtml"`). Attribution must use the sequence point's document, never
  "the file the method is in".

### 1.12 `[ExcludeFromCodeCoverage]`

```text
Shapes::Excluded   method attrs: [ExcludeFromCodeCoverage]
  02 1F 2A 5A 2A   ldarg.0; ldc.i4.s 42; mul; ret    // line 110:42-110:48
```

The attribute is just a CustomAttribute row. The compiler does nothing else,
and the method keeps its sequence points. In .NET 9 the attribute's
`AttributeUsage` is `Assembly | Class | Struct | Constructor | Method |
Property | Event`, with `Inherited = false`.

- **Attribution:** the tool must apply it to: the method; all methods of an
  excluded type, *including nested generated types* (display classes,
  state-machine structs); property and event accessors when it is on the
  property or event; and the whole assembly. Propagate it from a user method
  to its generated members via `[AsyncStateMachine]`/`[IteratorStateMachine]`
  and the `<Name>` prefix of lambda, local-function and display-class names.
  `Inherited = false` means a derived class is **not** excluded.

## 2. F# features

The F# source, with real line numbers:

```fsharp
17  let table = [| for i in 0 .. 9 -> i * i |]
20  let rec sumTo acc n = if n = 0 then acc else sumTo (acc + n) (n - 1)
23  let rec isEven n = if n = 0 then true else isOdd (n - 1)
24  and isOdd n = if n = 0 then false else isEven (n - 1)
27  let apply (f: int -> int) x = f x
28  let callOther (x: int) = System.Math.Abs x
30  let adder k = fun x -> x + k
32  type Shape =
33      | Circle of radius: float
34      | Rect of w: float * h: float
35      | Empty
37  type Person = { Name: string; Age: int }
39  let area s =
40      match s with
41      | Circle r -> 3.14 * r * r
42      | Rect (w, h) when w = h -> w * w
43      | Rect (w, h) -> w * h
44      | Empty -> 0.0
46  let classify (a: int) (b: int) =
47      match a, b with
48      | 0, 0 -> "origin"
49      | 0, _ -> "y-axis"
50      | _, 0 -> "x-axis"
51      | x, y when x = y -> "diagonal"
52      | _ -> "plane"
54  let inline twice x = x + x
55  let useInline y = twice y + 1
57  let evens n = seq { for i in 0 .. n do if i % 2 = 0 then yield i }
59  let fetchTask (x: int) = task {
60      do! Task.Delay 1
61      if x > 0 then return x * 2
62      else return -x }
64  let fetchAsync (x: int) = async {
65      do! Async.Sleep 1
66      return x + 1 }
68  let opt = Some 3
69  let bindOpt = opt |> Option.map (fun v -> v + 1)
71  let addAll k xs = List.map (fun x -> x + k) xs
73  let readFirst (path: string) =
74      use r = new System.IO.StringReader(path)
75      r.Read()
```

(Lines 5–14 define a `Probe` helper used by the chapter 3 experiments.)
`Program.fs` holds `[<EntryPoint>] let main argv = …`.

### 2.1 Modules, `[<EntryPoint>]` and `<StartupCode$…>`

An F# module is a static class with `[CompilationMapping(Module)]`. A
module-level value is **not** a static field of that class. It becomes a
static *property* whose getter reads a field stored in a separate type, in a
namespace whose name you cannot type:

```text
FsSamples.Lib::get_table   (tiny 1A)
  7E 21 00 00 04 2A        ldsfld <StartupCode$FsSamples>.$FsSamples.Lib::table@17; ret
                           (no sequence points)

<StartupCode$FsSamples>.$FsSamples.Lib::.cctor   (no attributes on the type or the method)
  IL_0000: 1F 0A 6A 8A 8D …  ldc.i4.s 10; conv.i8; conv.ovf.i.un; newarr Int32   // line 17:1-17:43
  IL_000F: br.s IL_0023 …    (the array-comprehension loop)
  IL_0016: ldloc.3; ldloc.3; mul; stelem.i4                                       // line 17:32-17:40
  IL_0023: … blt.un.s IL_0011                                                     // line 17:22-17:24
  IL_002A: stsfld table@17
  IL_002F: ldc.i4.3; call FSharpOption<int>::Some; stsfld opt@68                  // line 68:1-68:17
  IL_003A: call get_opt; stsfld option@1                                          // line 69:15-69:49
  …        (Option.map was inlined: a hand-made "if None then null else Some(v+1)", all hidden)
```

`main` is an ordinary static method with `[EntryPoint]`
(`Microsoft.FSharp.Core.EntryPointAttribute`; the CLI header's entry-point
token is what actually selects it).

- **Probe:** in the `.cctor` of the startup class, at lines 17, 68 and 69.
- **Attribution:** credit them to `Lib.fs` through the sequence points'
  document. The method lives in a type named
  `<StartupCode$FsSamples>.$FsSamples.Lib`, which no source file mentions.
- **Traps:** (a) A heuristic such as "skip types whose names contain `<` or
  `$`" drops every module-level `let` in the program. (b) The startup type is
  not `beforefieldinit`, so its `.cctor` runs precisely on first access to one
  of its fields (here, the first call to `get_table` and friends). `main`'s
  `deep` path calls only `isEven`, so it never runs the initializer at all. A test run that never touches `Lib.table` never
  runs line 17. That is honest, but surprising, because the user thinks of
  module values as "always initialized". (c) The array comprehension's loop
  uses `blt.un.s` on a 64-bit index (`conv.i8`), so its decoder needs the
  unsigned-branch opcodes the repository's disassembler lacks (chapter 3 §9).

### 2.2 Tail calls

F# emits the `tail.` prefix for calls in return position, but only when
`IlxGen.fs`'s `CanTailcall` allows it:

```fsharp
// dotnet/fsharp src/Compiler/CodeGen/IlxGen.fs, CanTailcall (abridged)
if not hasStructObjArg && Option.isNone ccallInfo (constrained call) && not withinSEH
   && not inRuntimeAsyncMethod && not hasByrefArg && not isDllImport && not isSelfInit
   && not makesNoCriticalTailcalls && not hasPinnedLocals && not hasStackAllocatedLocals
   && (sequel is Return / ReturnVoid / DiscardThen ReturnVoid as appropriate)
then Tailcall else Normalcall
```

For calls to .NET methods, `makesNoCriticalTailcalls = (newobj || not virt)`
("Don't tailcall for 'newobj', or 'call' to IL code"). The whole feature is
switched off by `--tailcalls-`, which the SDK passes in `Debug`.

What that produced, Release versus Debug:

| Function | Release IL (tail) | Debug IL | Why |
| --- | --- | --- | --- |
| `isEven` (calls `isOdd`) | `… 02 17 59 FE 14 28 11 00 00 06 2A` | `… 02 17 59 28 10 00 00 06 2A` | F#→F# call in return position |
| `apply f x` | `02 03 FE 14 6F 25 00 00 0A 2A` (`tail. callvirt FSharpFunc::Invoke`) | no `tail.` | virtual call to a closure |
| `addAll` | `… 03 FE 14 28 0C 00 00 2B 2A` (`tail. call List.map<…>`) | no `tail.` | MethodSpec call to F# code |
| `twice` (the `inline` body) | `02 02 FE 14 28 08 00 00 2B 2A` (`tail. call AdditionDynamic`) | no `tail.` | |
| `callOther` | `02 28 26 00 00 0A 2A` (**no `tail.`**) | same | non-virtual call to .NET IL code (`Math.Abs`) |
| `sumTo` (self-recursive) | **no call at all**: `… 10 01 10 00 2B EE` (`starg.s 1; starg.s 0; br.s IL_0000`) | same loop | self tail-recursion compiles to a loop |
| `readFirst` | `callvirt TextReader::Read` (no `tail.`) | same | inside `use` = inside a `try` (`withinSEH`) |

The number of `tail.` prefixes in `FsSamples.dll`: **21 in Release, 0 in
Debug**.

**The probe experiment** (chapter 3 §7.11, run for real on `isEven`/`isOdd`
with 10-byte `ldc.i4 N; call Probe.Hit` probes):

```text
isEven Release, probes at sequence points 0x00, 0x04, 0x06:
BE | 20 00000000 28 29000006 | 00 02 2D 0C | 20 01000000 28 29000006 | 17 2A |
     20 02000000 28 29000006 | 02 17 59 FE 14 28 11000006 2A
     └── probe for line 23:44 ──┘ └ the original "ldarg.0; ldc.i4.1; sub; tail. call isOdd; ret"
```

| Variant | Verified? | `isEven 10000000` |
| --- | --- | --- |
| Original Release | yes | `true` |
| Original Debug (no `tail.`) | yes | **`Stack overflow.`**, process killed |
| Probes before each sequence point (above), in `isEven` and `isOdd` | yes | `true`; `isEven`'s `if` probe hit 5,000,001 times, its `true` probe once, each recursive-call probe 5,000,000 times |
| Probe between `tail.` and `call` | `TailCall` error | `InvalidProgramException` |
| Probe between `call` and `ret` (an "exit probe") | `TailRet` error | `InvalidProgramException` |
| Probes fine, but `tail.` removed | **yes** | **`Stack overflow.`** |

- **Probe:** before the sequence point's first instruction. In F#, the
  sequence point for a tail-call expression always starts at or before the
  argument loads, never between `tail.` and the call, so "probe before the
  sequence point" is automatically safe.
- **Traps:** (a) Never add method-exit probes in F# (or anywhere `tail.` can
  appear). Use entry and line probes only. (b) Never "simplify" by dropping
  `tail.`: verification passes and deep recursion crashes. (c) Coverage of a
  Debug build exercises different IL from Release. A test suite that passes
  under Debug coverage can still differ from Release on stack depth, in either
  direction. (d) Self-recursion is a loop, so a line probe on the recursive
  line counts iterations.

### 2.3 Closures: `FSharpFunc` subclasses

```text
FsSamples.Lib::addAll   [CompilationArgumentCounts(1,1)]   tiny 3E
  02 73 6A 00 00 06 03 FE 14 28 0C 00 00 2B 2A
  ldarg.0; newobj addAll@71::.ctor(k); ldarg.1; tail. call ListModule::Map<int,int>; ret   // line 71:19-71:47

FsSamples.Lib/addAll@71   : FSharpFunc<int,int>   (no custom attributes on the type!)
  .ctor   [CompilerGenerated, DebuggerNonUserCode]   02 28 64 00 00 0A 02 03 7D 20 00 00 04 2A
          ldarg.0; call FSharpFunc<int,int>::.ctor; ldarg.0; ldarg.1; stfld k; ret   (no sequence points)
  Invoke  (no attributes)   03 02 7B 20 00 00 04 58 2A   ldarg.1; ldarg.0; ldfld k; add; ret   // line 71:38-71:43
```

Two things about F# closures that differ from C#:

1. **The name encodes the binding and line**: `addAll@71`, `fetchAsync@66-1`,
   `main@7-1`. The suffix `-n` disambiguates several closures on the same line.
   Closures are nested types of the module class, one class per lambda.
2. **Arity analysis removes many closures.** `let adder k = fun x -> x + k`
   did *not* produce a closure class. It became a two-argument static method
   `adder(k, x)` (`03 02 58 2A`, `[CompilationArgumentCounts(1,1)]`). Closures
   are built only where a function is partially applied or passed as a value.
   In `Program.main`, the user lambda `fun (_, h) -> h <> 0` became `main@7`
   (its `Invoke` has line 7:92-98), while the `printfn` calls produced
   `main@7-1`, `main@9-2`, `main@9-3` and `main@9-4`, format-string plumbing
   with **no** visible sequence points.

- **Probe:** in `Invoke` at its sequence point.
- **Attribution:** credit line 71 in `Lib.fs`. The closure *type* is not
  `[CompilerGenerated]`; only its `.ctor` is.
- **Traps:** a closure's `.ctor` has no sequence point, and neither do
  `printf` closures, so the sequence-point rule handles them. A rule based on
  the `CompilerGenerated` attribute would *keep* the closure types and *drop*
  nothing useful.

### 2.4 Discriminated unions and records

`type Shape = Circle | Rect | Empty` (3 source lines) produces nested classes
`Shape/Circle`, `Shape/Rect`, `Shape/_Empty`, three `@DebugTypeProxy` classes,
and these members on `Shape`: `NewCircle`, `NewRect`, `get_Empty`,
`get_IsCircle`/`IsRect`/`IsEmpty`, `get_Tag`, `__DebugDisplay`, `ToString`,
three `CompareTo` overloads, two `GetHashCode`, four `Equals`, plus
module-level helpers `CompareTo$cont@32`, `CompareTo$cont@32-1` and
`Equals$cont@32`. The record `Person` gets `get_Name`, `get_Age`, `.ctor`,
`ToString`, 3×`CompareTo`, 2×`GetHashCode` and 4×`Equals`.

| Member group | Attributes | Visible sequence points |
| --- | --- | --- |
| `New*`, `get_Empty` | `[CompilationMapping(UnionCase)]` | none |
| `Is*`, `Tag`, `__DebugDisplay`, `.ctor` | `[CompilerGenerated, DebuggerNonUserCode]` | none |
| `CompareTo`, `Equals`, `GetHashCode`, `ToString` | `[CompilerGenerated]` | **none** (many hidden ones) |
| `CompareTo$cont@32` (in the *module* type) | `[CompilerGenerated]` | none (26+ hidden) |
| Record `get_Name`, `.ctor`, … | | none |

- **Probe:** none. All structural equality and comparison code is outside the
  sequence-point world.
- **Traps:** these methods are big and branchy. `Shape::Equals(Shape,
  IEqualityComparer)` has 14 hidden sequence points and dozens of branches. IL
  branch coverage over "all methods" is dominated by them. The `$cont@32`
  helpers live in the *module* class (`Lib`), not in `Shape`, so excluding by
  "members of the union type" misses them. The sequence-point rule excludes
  them all.

### 2.5 Pattern matching: decision trees

```text
area (Release)                                       source order: Circle, Rect-when, Rect, Empty
IL_0000: 00                    nop                   // line 40:5-40:17  ("match s with")
IL_0001: 02 0A 06              ldarg.0; stloc.0; ldloc.0      // hidden
IL_0004: 75 … 2D 22            isinst Rect;   brtrue.s IL_002D    ← tests Rect first
IL_000B: 06 75 … 2D 55         isinst _Empty; brtrue.s IL_0068
IL_0013: 02 74 … 7B …          castclass Circle; ldfld _radius    // hidden   (Circle is the fallthrough)
IL_001F: 23 1F85EB51B81E0940   ldc.r8 3.14 …                      // line 41:19-41:31
IL_002D: 02 74 … 0C            castclass Rect; stloc.2
IL_0034: 08 7B _w 08 7B _h FE 01 2C 12   w = h? ; brfalse.s IL_0056   // line 42:24-42:29  (the guard)
IL_0044: 08 7B _w 0B 08 7B _h 0D       bind w, h      // hidden
IL_0052: 07 07 5A 2A           w * w                  // line 42:33-42:38
IL_0056: 08 7B _w 0B 08 7B _h 0D       bind w, h AGAIN // hidden   ← same source, second copy
IL_0064: 07 09 5A 2A           w * h                  // line 43:22-43:27
IL_0068: 23 0…0 2A             0.0                    // line 44:16-44:19

classify (Release)
IL_0002: 45 01000000 10000000  switch (IL_001B)       a == 0 ?     // hidden  (1-entry switch = "== 0")
IL_000C: 45 01000000 1E000000  switch (IL_0033)       b == 0 ?     // hidden
IL_0015: 02 03 33 26           a <> b → "plane"                     // line 51:17-51:22  (guard, before lines 48-50 in IL order)
IL_0019: 2B 1E                 br "diagonal"
IL_001B: 03 45 01000000 02000000 2B 06    b == 0 ? "origin" : "y-axis"   // hidden
IL_0027: "origin" // 48   IL_002D: "y-axis" // 49   IL_0033: "x-axis" // 50
IL_0039: "diagonal" // 51:26   IL_003F: "plane" // 52
```

The F# compiler turns a `match` into a decision tree that tests things in
*its* order, using `isinst`, `switch` with one entry (`45 01 00 00 00 …` is
"if the value is 0, jump") and duplicated binding code.

- **Probe:** at each rule's result sequence point and each guard's.
- **Attribution:** the tests are hidden or belong to the `match` line (40,
  47). Result expressions get their own sequence points.
- **Traps:** (a) **IL order is not source order.** In `classify`, line 51's
  guard runs before lines 48–50's results appear in the IL. Do not infer
  "line *n* was reached so lines < *n* were too". (b) Binding code is
  **duplicated** (`IL_0044` and `IL_0056` both bind `w, h` for line 42 versus
  line 43), so one source pattern maps to several IL ranges. (c) A one-entry
  `switch` is a two-way branch. Branch-coverage counting by "switch arms" would
  count 2 where the user sees one test. (d) Debug orders things differently
  again (its `area` tests Rect, then Empty, then `br` to Circle). Never
  key anything on IL shape.

### 2.6 `inline` functions

```text
FsSamples.Lib::twice     02 02 FE 14 28 08 00 00 2B 2A   // line 54:22-54:27
                         ldarg.0; ldarg.0; tail. call LanguagePrimitives::AdditionDynamic<…>; ret
FsSamples.Lib::twice$W   (witness-passing variant)        // line 54
FsSamples.Lib::useInline 02 02 58 17 58 2A                // line 55:19-55:30
                         ldarg.0; ldarg.0; add; ldc.i4.1; add; ret   ← twice's body, inlined
```

F# inlines `inline` functions at every F# call site. Their compiled bodies
(`twice`, and `twice$W` for statically resolved type parameters) exist only
for reflection and for other .NET languages. For a generic `inline` the body
falls back to the slow `AdditionDynamic`.

- **Probe:** there is no IL at the call site that belongs to line 54. The
  inlined `add` sits under `useInline`'s line-55 sequence point.
- **Attribution:** executions of `twice` are credited to its *callers'*
  lines. Line 54 would show as **never hit** even when it ran a million times.
  The honest choices are to exclude `inline` function bodies from the report
  (they are identifiable from the F# signature-data resource, or by policy) or
  to mark them "not measurable".
- **Traps:** do not "fix" this by instrumenting `twice`. The probe would only
  fire for reflection callers.

### 2.7 `seq { }`

```text
FsSamples.Lib::evens     02 14 16 16 73 57 00 00 06 2A   // line 57:15-57:67
                         ldarg.0; ldnull; ldc.i4.0; ldc.i4.0; newobj evens@57::.ctor; ret
FsSamples.Lib/evens@57   : GeneratedSequenceBase<int>    [CompilationMapping]
  GenerateNext (fat, 166 bytes): state switch on pc-1 → 3 targets;
      visible sequence points all on line 57 (0x28: "0 .. n", 0x55/0x56: "if …", 0x5B: "yield i", 0x6F: "in")
  Close, get_CheckClose: hidden-only; GetFreshEnumerator, get_LastGenerated: [CompilerGenerated, DebuggerNonUserCode]
```

- **Probe:** in `GenerateNext`, at the visible points. The kickoff `evens`
  method has one sequence point (the whole `seq` expression), which is hit at
  *creation*, not iteration, so a line-57 hit does not prove the body ran.
- **Traps:** a one-line `seq` makes line coverage meaningless (creation alone
  marks it hit). Sequence-point (column-level) coverage distinguishes
  "created" from "iterated". The `GenerateNext` state machine uses `switch`
  dispatch plus a long `br` (`38 76 00 00 00`), like C# iterators.

### 2.8 `task { }`: resumable state machines

F# 6+ compiles `task { }` into a **struct** state machine, just as C# does,
through "resumable code" in FSharp.Core and the compiler:

```text
FsSamples.Lib::fetchTask   fat, 68 bytes                         // line 59:26-59:30 ("task")
  ldloca.s 0; initobj fetchTask@59; … stfld x; …
  call AsyncTaskMethodBuilder<int>::Create; … call Start<fetchTask@59>(ref); … get_Task; ret

FsSamples.Lib/fetchTask@59   struct  [CompilerGenerated, CompilationMapping]
  fields: ResumptionPoint, Data (TaskStateMachineData<int>: Result, MethodBuilder), x, awaiter
  MoveNext: fat, 301 bytes, MaxStack 5 (real need: 3)
    EH: 01 10 00 00 | 00 00 19 00 ED 06 01 0C 01 00 00 01
        catch [System.Runtime]System.Object: try [0x19,0x106) handler [0x106,0x112)
    visible sequence points: 0x2B line 60 (do! Task.Delay 1), 0x7B and 0x85 line 61, 0xA0 line 62
    plus 37 hidden ones
```

Compared with C#:

| | C# `async` | F# `task { }` |
| --- | --- | --- |
| Kickoff has sequence points | no | yes (`task` keyword, line 59) |
| Kickoff initializes the struct with | `ldloca.s` + `stfld` | `ldloca.s` + `initobj` |
| Attribute linking kickoff → state machine | `[AsyncStateMachine(typeof(…))]` | **none**: link by name `fetchTask@59` |
| Catch-all clause type | `System.Exception` | **`System.Object`**, then `castclass Exception` in the handler; `SetException` runs *after* the `try` |
| State dispatch | `brfalse`/`beq` chains | `switch` with one entry on `ResumptionPoint − 1` |
| Stack at joins | empty | **non-empty**: `IL_0060` and `IL_00D3` are joins with depth 1 (chapter 3 §6) |
| Dead branches | rare | `ldc.i4.0; brfalse.s` (`IL_0050`): constant conditions left by resumable-code expansion |

- **Probe:** at the four visible points. Line 61 has two (`if x > 0` and
  `return x * 2`).
- **Attribution:** credit `fetchTask@59::MoveNext` lines to `fetchTask` by
  name: strip `@<line>` and match the enclosing module's method.
- **Traps:** (a) The small EH table's single try is already 237 bytes
  (`0xED`), so even four short probes force a fat EH table (chapter 3 §7.6).
  (b) A rewriter that assumes "the stack is empty at every branch target"
  (false in general, but true often enough to be tempting) breaks here.
  (c) Constant branches (`ldc.i4.0; brfalse.s`) produce "branches" one side
  of which can never run. Branch coverage must exclude branches in hidden
  ranges. (d) When the compiler cannot compile resumable code statically,
  it warns (FS3511) and FSharp.Core falls back to a *dynamic* implementation,
  so the IL changes shape completely. (Both of our builds, Debug included,
  were compiled statically.) Key
  on sequence points, not on shapes.

### 2.9 `async { }`: a chain of closures

`async { }` is older and works differently. There is no state machine, just
builder calls with continuation closures:

```text
fetchAsync           call get_DefaultAsyncBuilder; ldarg.0; newobj fetchAsync@65(x);
                     tail. callvirt FSharpAsyncBuilder::Delay; ret               // line 64:27-64:32 ("async")
fetchAsync@65::Invoke   ldc.i4.1; call Async::Sleep …; newobj fetchAsync@66-1(x);
                        newobj fetchAsync@65-3(sleep, cont); tail. call AsyncPrimitives::MakeAsync   // line 65
fetchAsync@66-1::Invoke ldfld x; ldc.i4.1; add; …; newobj fetchAsync@66-2(v);
                        tail. call AsyncPrimitives::MakeAsync                    // line 66
fetchAsync@66-2::Invoke, fetchAsync@65-3::Invoke   plumbing, no sequence points
```

- **Probe:** in each closure's `Invoke` at its single sequence point. Each
  source line becomes its own method, entered once per execution.
- **Traps:** every `Invoke` ends in a `tail.` call, so the whole `async`
  pipeline depends on tail calls (§2.2). Exit probes are impossible here, and
  removing `tail.` makes long async loops grow the stack.

### 2.10 `use`: try/finally

```text
readFirst  fat, 36 bytes, EH: 01 10 00 00 | 02 00 07 00 09 10 00 12 00 00 00 00   finally [0x07,0x10) → [0x10,0x22)
IL_0000: ldarg.0; newobj StringReader; stloc.0                   // line 74
IL_0007: ldloc.0; callvirt TextReader::Read; stloc.1             // line 75  (no tail.: inside a try)
IL_000E: DE 12 leave.s IL_0022
IL_0010: ldloc.0; isinst IDisposable; stloc.2; ldloc.2 …         (hidden) dispose-if-not-null
IL_0020: DC endfinally
IL_0021: DC endfinally                                           // hidden  (two endfinally: both paths)
IL_0022: ldloc.1; ret                                            // hidden
```

The same shape as C# `using`, with one F# quirk: **two `endfinally`
instructions** (one per branch of the null check). A rewriter must treat every
`endfinally` as a block terminator, not only the last instruction of the
handler. The return value travels through a local, because a `tail.` call is
illegal inside a protected region.

## 3. Summary table

| Feature | Where the line probe goes | Exclude or attribute | Main traps |
| --- | --- | --- | --- |
| Auto-property | accessor's one sequence point | policy (`SkipAutoProps`) | `[CompilerGenerated]` but has a sequence point |
| Record | primary `.ctor`, positional accessors | synthesized members have no sequence points | copy constructor's sequence point on `ret`; IL branches in `Equals` |
| C# lambda | in `<M>b__n` | credit to the line; propagate exclusion from `<M>` | delegate-cache branch; unstable ordinals |
| Local function | in `<M>g__Name\|…` | the method itself is `[CompilerGenerated]` | struct closure; no `.ctor` |
| Iterator | in `MoveNext` | via `[IteratorStateMachine]` | kickoff has no sequence points; fault clauses |
| Async | in `MoveNext` | via `[AsyncStateMachine]` | catch-all swallows probe faults; long dispatch branches; fat EH |
| Switch expression / patterns | arm results and guards | DAG belongs to the switch line | IL branches ≠ arms; widening cascades |
| `using`/`lock`/`foreach` | visible points, including `}` on `leave.s` | finally bodies hidden | `constrained.` in finally; 3 points per `foreach` line |
| `stackalloc` | ordinary | – | keep InitLocals; `localloc` unverifiable baseline |
| `checked` | ordinary | – | probes must not use `add.ovf` |
| `#line hidden` | none in hidden ranges | the document comes from the sequence point | non-empty stack at the next visible point |
| `[ExcludeFromCodeCoverage]` | none | propagate to generated members, accessors, nested types | `Inherited = false` |
| F# module values | `<StartupCode$…>::.cctor` | credit by document | names with `<`/`$`; lazy init |
| F# tail calls | before the sequence point (before `tail.`) | – | never exit probes; never drop `tail.`; Debug ≠ Release |
| F# closures | `Invoke` | type is **not** `[CompilerGenerated]` | arity analysis removes expected closures |
| F# unions/records | none | no sequence points | `$cont@` helpers in the module type |
| F# `match` | rule results and guards | tests are hidden | IL order ≠ source order; duplicated bindings |
| F# `inline` | none possible | exclude, or report "not measurable" | the body only runs via reflection |
| F# `seq` | `GenerateNext` | kickoff line = creation | one-line `seq` is trivially "covered" |
| F# `task` | `MoveNext` | link by name `@line` | non-empty stack joins; `catch object`; dead branches |
| F# `async` | each closure's `Invoke` | link by name | every step is a tail call |

## 4. Exercises

1. A report shows `<FetchAsync>d__10.MoveNext` at 80 % and `FetchAsync` at
   0 % with no lines. What went wrong, and what should the report show?
2. Your filter excludes every method with `[CompilerGenerated]`. List three
   pieces of *user* code from this chapter that disappear.
3. Why does `foreach` produce three sequence points on one line, and what does
   that do to "hit count per line"?
4. In F# Release, which of these get `tail.`: `isEven → isOdd`, `callOther →
   Math.Abs`, `sumTo → sumTo`, `r.Read()` inside `use`? Why?
5. You add an "exit probe" before every `ret` to measure method completions.
   Name one C# and one F# construct from this chapter where that breaks or
   misleads.
6. `Shapes.Hidden` in Release: what is the stack depth at the sequence point for
   line 106, and what MaxStack does a 2-deep probe there need?
7. How do you link `fetchTask@59::MoveNext` to `fetchTask`, and
   `<Evens>d__11::MoveNext` to `Evens`?
8. A user writes `[ExcludeFromCodeCoverage] static async Task M() { … }`. Which
   methods must your tool skip?

### Answers

1. The tool attributed by method instead of by sequence point. The kickoff
   method has no sequence points. All of `FetchAsync`'s lines live in
   `MoveNext`. The report should show one method, `FetchAsync`, at 80 %, using
   `[AsyncStateMachine]` to fold `MoveNext` into it.
2. Any three of: local function `<UsesLocal>g__Helper|14_0` (the method is
   `[CompilerGenerated]`); lambdas `<Adder>b__0` and `<StaticLambda>b__13_0`
   (their types are); async and iterator `MoveNext` (their types are); the F#
   `fetchTask@59::MoveNext` (its type is). Auto-property accessors also vanish,
   which may or may not be intended.
3. `foreach (var it in items)` lowers to `GetEnumerator()` (span `items`),
   `MoveNext()` (span `in`) and `Current` (span `var it`), each its own
   statement with its own sequence point. A line-level count that sums sequence
   points is about 2× the iteration count (`var it` + `in` per iteration, plus
   `items` once and the final `in`). Report "hit / not hit", or the maximum
   count per line, not the sum.
4. Only `isEven → isOdd`. `Math.Abs` is a non-virtual call to .NET IL code
   (`makesNoCriticalTailcalls`). `sumTo` is self-recursive and becomes a `br`
   loop. `r.Read()` is inside a `try` (`withinSEH`).
5. F#: any `tail. call … ret` (for example `isEven`, every `async` `Invoke`).
   An instruction between the call and `ret` is invalid IL (`TailRet`). C#: an
   async method "completes" at `ret` every time it *suspends*, so an exit probe
   counts suspensions, not completions. Iterators likewise return after every
   `yield`.
6. Depth 1 (the computed `b` is on the stack at `ret`). MaxStack must be at
   least 1 + 2 = 3. The tiny header's implicit 8 already covers it, so the body
   can stay tiny if the code stays under 64 bytes.
7. F#: by name. Strip `@59`, find `fetchTask` in the declaring module
   (`FsSamples.Lib`), and cross-check that the sequence points' document and
   lines fall inside `fetchTask`'s span. C#: `Evens` carries
   `[IteratorStateMachine(typeof(<Evens>d__11))]`, so follow the attribute's
   type argument.
8. `M` (the kickoff), every method of `<M>d__N` (through
   `[AsyncStateMachine]`), and every lambda, local function or display class
   whose name starts with `<M>` (or `<M>g__`/`<>c__DisplayClass` whose lambdas
   are named `<M>b__…`).

## 5. Rewriter checklist

- [ ] Decide probe sites **only** from visible sequence points in the PDB.
      Never from attributes, type names or IL shapes.
- [ ] Attribute hits by sequence-point document and line. Support `#line`
      documents other than the method's file.
- [ ] Fold generated methods into user methods with `[AsyncStateMachine]`,
      `[IteratorStateMachine]`, and the name patterns `<M>b__`, `<M>g__`,
      `<>c__DisplayClass`, F# `name@line[-n]`.
- [ ] Apply `[ExcludeFromCodeCoverage]` to methods, types (including nested
      generated types), accessors and assemblies, and propagate it through the
      links above. Do not inherit it to derived types.
- [ ] Make auto-property inclusion an explicit option.
- [ ] Do not report methods that have no visible sequence points, and do not
      count their branches.
- [ ] Count branches only between distinct visible sequence points, or per
      arm. Exclude branches whose condition lies in a hidden range (await
      completion checks, delegate caches, F# constant branches).
- [ ] Assume Release IL: non-empty stacks at sequence points and joins, no
      `nop`s, struct state machines.
- [ ] Never emit exit probes. Never move, drop or separate `tail.`.
- [ ] Handle fault clauses, filters, multiple `endfinally` per handler, and
      `catch object`.
- [ ] Expect async and iterator bodies to need branch widening and fat EH
      tables.
- [ ] Make probes infallible. They run inside compiler catch-alls that turn
      exceptions into faulted tasks.
- [ ] Treat F# `inline` bodies and `<StartupCode$…>` initializers deliberately:
      exclude the first (not measurable), include the second (real module
      code).
- [ ] Test every feature in this chapter in **both** Debug and Release, and in
      F# with `--tailcalls+` and `--tailcalls-`.

## 6. Sources

- The samples: `Samples/Ch5.cs`, `Faults/Faults.cs`, `FsSamples/Lib.fs`,
  built with the .NET SDK 9.0.118. The dumps come from an SRM-based tool and
  are cross-checked with `dotnet-ildasm` and ILVerify 9.0.0.
- dotnet/fsharp `src/Compiler/CodeGen/IlxGen.fs`: `CanTailcall` and the
  `makesNoCriticalTailcalls` rule for .NET calls.
- .NET SDK `sdk/9.0.118/FSharp/Microsoft.FSharp.NetSdk.props`: `Tailcalls`
  defaults per configuration.
- `System.Reflection.Metadata.SequencePoint.HiddenLine` (`0xFEEFEE`) and
  `System.Diagnostics.CodeAnalysis.ExcludeFromCodeCoverageAttribute`
  (its `AttributeUsage` was read by reflection on .NET 9.0.17).
- Chapter 3 of this series for the encoding, verification and rewriting rules
  the traps refer to.
