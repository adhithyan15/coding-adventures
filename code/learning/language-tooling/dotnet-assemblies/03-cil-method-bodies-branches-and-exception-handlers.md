<!-- learning-concepts: clr-bytecode-disassembler -->
# Chapter 3: CIL Method Bodies, Branches and Exception Handlers

Chapters 1 and 2 got us from a file on disk to a metadata table that says
"method 3 lives at RVA `0x2071`". This chapter is about what sits at that
address: a **method body**. A method body is a small header, a run of Common
Intermediate Language (CIL) instructions, and, sometimes, a table of exception
handlers. A coverage tool lives or dies in this chapter. It works by taking a
method body apart, splicing extra instructions ("probes") into it, and putting
it back together so that the runtime cannot tell anything happened except that
some counters went up.

An analogy that holds up well: a method body is a **cassette tape with a
printed track list**. The instructions are the tape. Branches are written
instructions such as "skip forward 8 bytes". The exception table is the track
list on the sleeve: "the `try` runs from byte 0 to byte 9, its `catch` from 9
to 14". Splice 21 bytes of new tape into the middle and every "skip forward N"
that crosses the splice is now wrong. So is every track-list entry after it. A
rewriter's whole job is to fix all of those numbers, and to know which splices
are illegal no matter how carefully the numbers are fixed.

```text
 MethodDef row ──RVA──► ┌──────────────┐
                        │ header       │ 1 byte (tiny) or 12 bytes (fat)
                        ├──────────────┤
                        │ CIL code     │ CodeSize bytes
                        ├──────────────┤
                        │ (padding)    │ to a 4-byte boundary
                        ├──────────────┤
                        │ EH section   │ only if header flag MoreSects is set
                        └──────────────┘
```

Every byte shown in this chapter came from real assemblies built for it. Each
dump was cross-checked three ways: by hand with `xxd`, with an independent
decoder built on `System.Reflection.Metadata`, and with Microsoft's `ILVerify`.
Section 9 lists what the repository's own Python decoders get wrong on the same
files.

## 0. The lab

| Item | Value |
| --- | --- |
| SDK | .NET SDK 9.0.118, runtime 9.0.17, Linux x64 |
| C# sample | `Samples.dll`, a `net9.0` class library, built `-c Release` and `-c Debug` with portable PDBs and `<Deterministic>true` |
| Second C# sample | `Faults.dll`, one iterator method (the only way to get Roslyn to emit a `fault` clause) |
| F# sample | `FsSamples.dll`, built in both configurations (chapter 5 uses it heavily) |
| Third-party IL | `System.Runtime.CompilerServices.Unsafe.dll` 6.0 (written in IL by hand, the only real `unaligned.` we found) |
| Cross-checks | `xxd`; a small SRM-based dumper; `dotnet-ildasm` 0.12.2; `ILVerify` 9.0.0 |
| Rewriter | A scratch Python rewriter (about 400 lines) that inserts probes, then appends the new bodies to the last PE section and repoints the MethodDef RVAs, followed by a host program that runs the result |

The C# methods we study in this chapter, with their real line numbers (the line
numbers matter later, because sequence points refer to them):

```csharp
16  public static int Add(int a, int b) => a + b;
18  public static int SumTo(int n)
19  {
20      int s = 0;
21      for (int i = 0; i < n; i++)
22          s += i;
23      return s;
24  }
26  public static string Name(int d)
27  {
28      switch (d)
29      {
30          case 0: return "zero";
31          case 1: return "one";
32          case 2: return "two";
33          case 3: return "three";
34          default: return "many";
35      }
36  }
38  public static int ParseOr(string s)
39  {
40      try
41      {
42          return int.Parse(s);
43      }
44      catch (FormatException)
45      {
46          return -1;
47      }
48      finally
49      {
50          Console.WriteLine("done");
51      }
52  }
54  public static int Filtered(string s)
55  {
56      try
57      {
58          return int.Parse(s);
59      }
60      catch (Exception e) when (e.Message.Length > 3)
61      {
62          return -2;
63      }
64  }
66  static volatile int _flag;
67  public static int ReadFlag() => _flag;
69  public static string Show<T>(T x) => x.ToString();
71  public static string FirstToString<T>(T[] a) => a[0].ToString();
74  public static long Long(int n)              // a loop body of 16 statements
```

## 1. Finding the body

The MethodDef table row for `Ch3.Add` (row 3) is 14 bytes, at file offset
`0xFCE`:

```text
00000fce: 7120 0000 0000 9600 d201 de02 0200
          └──RVA──┘ └Impl┘└Flg┘└Nam┘└Sig┘└Par┘
          RVA            = 0x00002071
          ImplFlags      = 0x0000   (IL, managed)
          Flags          = 0x0096   (Public | Static | HideBySig)
          Name           = #Strings[0x01D2]  "Add"
          Signature      = #Blob[0x02DE]     00 02 08 08 08
                                             │  │  └──┴──┴─ int32 (ret), int32, int32
                                             │  └─ 2 parameters
                                             └─ DEFAULT calling convention, no 'this'
          ParamList      = 2
```

`.text` has VirtualAddress `0x2000` and PointerToRawData `0x200`, so RVA
`0x2071` is at file offset `0x2071 - 0x2000 + 0x200 = 0x271`. Note that the
address is odd. **Tiny bodies are packed with no alignment at all.** The
previous body (`Probe::.cctor`, tiny, 13 bytes of code) starts at `0x2063`
and ends exactly where `Add` begins. Fat bodies, as we will see, always start
on a 4-byte boundary.

An RVA of 0 means "no body" (abstract, `extern`, `runtime` or P/Invoke
methods). A decoder must skip those rows, not try to map RVA 0 to a section.

## 2. Body headers

### 2.1 The tiny header

```text
$ xxd -s 0x271 -l 5 Samples.dll
00000271: 1202 0358 2a

  12 = 0001 0010
       └─┬──┘ └┴─ low 2 bits = 10b = CorILMethod_TinyFormat (2)
         └─ high 6 bits = 000100b = 4 = CodeSize
  02 03 58 2A = ldarg.0  ldarg.1  add  ret
```

The whole header is one byte: two format bits and a six-bit code size. A tiny
method therefore has:

| Property | Tiny value | Why |
| --- | --- | --- |
| Code size | 0 to 63 bytes | 6 bits |
| MaxStack | 8, implied | no room to store it |
| Locals | none | no room for a LocalVarSigTok |
| InitLocals | false | SRM's `MethodBodyBlock` reports `false` "for consistency with other readers" |
| Exception handlers | none | no MoreSects flag |

`System.Reflection.Metadata`'s encoder states the rule exactly
(`MethodBodyStreamEncoder.SerializeHeader`):

```csharp
bool isTiny = codeSize < 64 &&
              maxStack <= 8 &&
              localVariablesSignature.IsNil && (!hasDynamicStackAllocation || !initLocals) &&
              exceptionRegionCount == 0;
```

The `localloc` clause is subtle. A tiny body cannot say "zero my `localloc`
memory", so a body that uses `localloc` *and* wants zeroing must be fat.

`corhdr.h` also defines `CorILMethod_TinyFormat1 = 0x6` ("use this code if the
code size is odd"), a historical encoding. Every modern reader masks with `0x3`,
so `0x6` also reads as tiny. Do not emit it.

Another real tiny header: `Ch3.Name` starts with `DA` = `1101 1010b`, which
is format `10b` with size `110110b` = 54.

### 2.2 The fat header

```text
$ xxd -s 0x278 -l 32 Samples.dll          (Ch3.SumTo, RVA 0x2078: 4-aligned)
00000278: 1330 0200 1400 0000 0100 0011 160a 160b
00000288: 2b08 0607 580a 0717 580b 0702 32f4 062a

 offset  bytes          field
 +0      13 30          Flags+Size (u16 LE = 0x3013)
                          bits 0-1   11b  = CorILMethod_FatFormat (3)
                          bit  2     0    (reserved)
                          bit  3     0    CorILMethod_MoreSects (0x08): no EH section follows
                          bit  4     1    CorILMethod_InitLocals (0x10): zero all locals
                          bits 5-11  0
                          bits 12-15 3    header size in 4-byte units → 12 bytes
 +2      02 00          MaxStack      = 2
 +4      14 00 00 00    CodeSize      = 20
 +8      01 00 00 11    LocalVarSigTok = 0x11000001 (StandAloneSig row 1)
 +12     16 0A ...      the 20 bytes of CIL
```

Three things to notice:

1. **The size nibble is part of the format.** It is always 3 in practice. SRM
   rejects anything else (`BadImageFormatException: InvalidMethodHeader2`), so a
   writer must emit exactly `0x3_` in the high nibble.
2. **Flags and size share one little-endian `u16`.** Byte 0 holds the format,
   MoreSects and InitLocals bits. Byte 1 holds the size nibble. With an
   exception table, byte 0 becomes `1B` (`0x13 | 0x08`), as in `ParseOr`
   below.
3. **Roslyn sets InitLocals even when there are no locals.** `Ch3.NearLimit`
   is fat only because its code is 169 bytes. Its header is
   `13 30 02 00 A9 00 00 00 00 00 00 00`: InitLocals is set and the token is 0.
   Leave the flag alone. C#'s `[SkipLocalsInit]` is implemented by clearing it,
   so a rewriter that "normalizes" the flag changes behaviour.

### 2.3 Who chooses tiny or fat?

The producer does, and tiny is an optimization, not a requirement. The
hand-written IL in `System.Runtime.CompilerServices.Unsafe.dll` uses a fat
header for a 10-byte body that would fit in a tiny one:

```text
Unsafe::ReadUnaligned<T>(void*)   header 13 30 01 00 0A 00 00 00 00 00 00 00
                                  IL     02 FE 12 01 71 01 00 00 1B 2A
```

A reader must accept both. A writer may always choose fat; it costs 11 bytes.

### 2.4 What goes wrong if…

| Mistake | Effect |
| --- | --- |
| A body grows past 63 bytes and keeps a tiny header | The size field wraps (6 bits). The runtime reads too few bytes and trips over garbage or a truncated instruction. |
| You emit a fat body at an unaligned RVA | ECMA-335 II.25.4.3 requires fat headers on a 4-byte boundary. SRM's encoder aligns first (`Builder.Align(4)`). |
| You convert tiny to fat and set InitLocals | You change `localloc` semantics (memory becomes zeroed) and add cost. Preserve "tiny" behaviour by writing InitLocals = 0. |
| You copy MaxStack 8 from a tiny body into a fat header | It is safe if 8 is enough. Section 7.8 shows how to compute the real need. |

## 3. Opcode encoding

### 3.1 One byte, or `0xFE` and one byte

CoreCLR's master table `src/coreclr/inc/opcode.def` defines every opcode with
its stack behaviour, operand type and encoding. Parsing it (excluding the
`unused`, `illegal` and internal macro rows) gives **191 one-byte opcodes and
27 two-byte opcodes**. Every two-byte opcode starts with `0xFE`, whose own row
is `prefix1`. The bytes `0xF8` to `0xFF` are reserved as prefix bytes, which is
why no one-byte instruction lives there.

```text
02            ldarg.0          one byte, no operand
0F 00         ldarga.s 0       one byte + ShortInlineVar
FE 0A 00 00   ldarga 0         FE-prefixed + InlineVar (u16)
FE 01         ceq              FE-prefixed, no operand
```

### 3.2 Operand types

The operand type fully determines how many bytes follow the opcode. That is
what makes a linear decode possible without knowing anything about types:

| Operand type (opcode.def) | Bytes | Meaning | Examples |
| --- | --- | --- | --- |
| `InlineNone` | 0 | no operand | `add`, `ret`, `dup`, `tail.` |
| `ShortInlineVar` | 1 | u8 local/arg index | `ldarg.s`, `ldloca.s`, `stloc.s` |
| `ShortInlineI` | 1 | i8 constant (u8 alignment for `unaligned.`) | `ldc.i4.s`, `unaligned.` |
| `ShortInlineBrTarget` | 1 | i8 displacement | `br.s`, `leave.s` |
| `InlineVar` | 2 | u16 index | `ldloc`, `starg` (FE forms) |
| `InlineI` | 4 | i32 | `ldc.i4` |
| `ShortInlineR` | 4 | float32 | `ldc.r4` |
| `InlineBrTarget` | 4 | i32 displacement | `br`, `leave` |
| `InlineMethod` `InlineField` `InlineType` `InlineTok` `InlineString` `InlineSig` | 4 | metadata token | `call`, `ldsfld`, `newarr`, `ldtoken`, `ldstr`, `calli` |
| `InlineI8` | 8 | i64 | `ldc.i8` |
| `InlineR` | 8 | float64 | `ldc.r8` |
| `InlineSwitch` | 4 + 4n | u32 count, then n i32 displacements | `switch` |

Tokens are little-endian `u32`s whose top byte is the table: `0x06` MethodDef,
`0x0A` MemberRef, `0x2B` MethodSpec, `0x04` FieldDef, `0x01` TypeRef, `0x02`
TypeDef, `0x1B` TypeSpec, `0x11` StandAloneSig and `0x70` user string. So
`28 1F 00 00 0A` is `call 0x0A00001F` (MemberRef row 31, `Int32::Parse`). A
`call` operand can be any of `0x06`, `0x0A` or `0x2B`. Assuming "call means
MemberRef" is a real bug class (section 9).

### 3.3 Short forms are just compression

`ldarg.0` (`02`), `ldarg.s 0` (`0E 00`) and `ldarg 0` (`FE 09 00 00`) do the
same thing. Compilers pick the shortest. A rewriter that only *inserts* never
needs to change them, but a rewriter that adds a local or parameter may need
to widen `ldloc.s` to `ldloc` when an index passes 255. That is the same
"encoding has a range" problem as branches, which come next.

### 3.4 Prefixes

A prefix is an opcode that changes the *next* instruction. ECMA-335 III.2
defines six. `opcode.def` marks five of them with control-flow kind `META`:

| Prefix | Bytes | Operand | Must be followed by | Real example from our builds |
| --- | --- | --- | --- | --- |
| `constrained.` T | `FE 16` + token | type token | `callvirt` (or, since the static-virtual addendum, `call`/`ldftn`) | `Ch3.Show<T>`: `0F 00 FE 16 04 00 00 1B 6F 23 00 00 0A 2A` (`ldarga.s 0; constrained. !!T; callvirt Object::ToString`) |
| `volatile.` | `FE 13` | none | a load/store through an address or field (`ldsfld`, `ldind.*`, `cpblk`…) | `Ch3.ReadFlag`: `FE 13 7E 02 00 00 04 2A` (`volatile. ldsfld _flag`) |
| `readonly.` | `FE 1E` | none | `ldelema` | `Ch3.FirstToString<T>`: `02 16 FE 1E 8F 04 00 00 1B FE 16 …` (`readonly. ldelema !!T` then `constrained.`) |
| `unaligned.` N | `FE 12` + u8 | alignment 1, 2 or 4 | `ldind`, `stind`, `ldfld`, `stfld`, `ldobj`, `stobj`, `initblk`, `cpblk` | `Unsafe::ReadUnaligned<T>`: `02 FE 12 01 71 01 00 00 1B 2A` (`unaligned. 1 ldobj !!T`) |
| `tail.` | `FE 14` | none | `call`/`callvirt`/`calli`, **then `ret`** | F# `isEven` (Release): `… 02 17 59 FE 14 28 11 00 00 06 2A` |
| `no.` | `FE 19` (ECMA) | u8 flags | `castclass`, `unbox`, `ldelem*`, `stelem*`, `ldfld`… | **None.** CoreCLR's `opcode.def` line 319 lists `0xFE 0x19` as `CEE_UNUSED69`. `System.Reflection.Emit.OpCodes` has no `no.` field. Treat `FE 19` as invalid input. |

Prefixes can stack. `FirstToString` has `readonly.` on one instruction and
`constrained.` on the next, and ECMA allows `unaligned. volatile.` on a single
instruction. A decoder must remember "pending prefixes" until it reaches a
non-prefix opcode. A rewriter must treat the prefixes and their instruction as
**one indivisible unit**.

In .NET 9 the CoreLib copy of `Unsafe.ReadUnaligned` is an `[Intrinsic]` whose
IL body is a stub (`ldtoken; call GetTypeFromHandle; …; newobj
PlatformNotSupportedException; throw`). The JIT replaces it, so the IL is not
what runs. A rewriter must never instrument `[Intrinsic]` bodies. The real
`unaligned.` above comes from the out-of-band NuGet copy.

## 4. Branches

### 4.1 The offset base is the end of the instruction

```text
Ch3.SumTo (Release), with sequence points from the PDB:

IL_0000: 16        ldc.i4.0                  // line 20  s = 0
IL_0001: 0A        stloc.0
IL_0002: 16        ldc.i4.0                  // line 21  i = 0
IL_0003: 0B        stloc.1
IL_0004: 2B 08     br.s     IL_000E          // hidden
                   └ disp +8, measured from 0x06 (the byte after the operand)
IL_0006: 06        ldloc.0                   // line 22  s += i
IL_0007: 07        ldloc.1
IL_0008: 58        add
IL_0009: 0A        stloc.0
IL_000A: 07        ldloc.1                   // line 21  i++
IL_000B: 17        ldc.i4.1
IL_000C: 58        add
IL_000D: 0B        stloc.1
IL_000E: 07        ldloc.1                   // line 21  i < n
IL_000F: 02        ldarg.0
IL_0010: 32 F4     blt.s    IL_0006          disp 0xF4 = -12, from 0x12 → 0x06
IL_0012: 06        ldloc.0                   // line 23  return s
IL_0013: 2A        ret
```

The rule is simple: `target = offset_of_next_instruction + displacement`. For
`br.s` that is `start + 2 + d8`; for `br` it is `start + 5 + d32`; for
`switch` it is the end of the *whole* `switch` instruction (section 4.3). SRM's
`ControlFlowBuilder.BranchInfo` encodes the same rule: "Label offsets are
calculated from the end of the instruction that contains them."

This is Roslyn's standard loop shape: the condition sits at the bottom and is
entered by a forward `br.s`. The loop has a short forward jump in and a short
backward jump out, so inserting a probe anywhere inside the body moves both
displacements.

### 4.2 Short and long forms

There are 14 short branch opcodes with an `i8` displacement, and each has a long
twin with an `i32`:

| Short | Long | Short | Long |
| --- | --- | --- | --- |
| `2B br.s` | `38 br` | `33 bne.un.s` | `40 bne.un` |
| `2C brfalse.s` | `39 brfalse` | `34 bge.un.s` | `41 bge.un` |
| `2D brtrue.s` | `3A brtrue` | `35 bgt.un.s` | `42 bgt.un` |
| `2E beq.s` | `3B beq` | `36 ble.un.s` | `43 ble.un` |
| `2F bge.s` | `3C bge` | `37 blt.un.s` | `44 blt.un` |
| `30 bgt.s` | `3D bgt` | **`DE leave.s`** | **`DD leave`** |
| `31 ble.s` | `3E ble` | | |
| `32 blt.s` | `3F blt` | | |

For the `br` family the long opcode is the short one plus 13 (`0x2B + 0x0D =
0x38`). **`leave` breaks the pattern**: `leave.s` is `0xDE` and `leave` is
`0xDD`. Map by name (`"leave.s" → "leave"`), never by arithmetic.

A short displacement covers −128…+127 bytes from the end of a 2-byte
instruction. Real code runs right up to that edge. `Ch3.Long`, a loop of 16
statements, compiles to:

```text
IL_0005: 2B 7A     br.s  IL_0081     disp +122
...                                  (the 0x7A-byte loop body)
IL_0083: 32 82     blt.s IL_0007     disp 0x82 = -126   ← two bytes from the limit
```

A single 21-byte probe anywhere inside that loop pushes `blt.s` out of range.

### 4.3 `switch` tables

```text
Ch3.Name (Release, tiny, 54 bytes):
IL_0000: 02                      ldarg.0
IL_0001: 45                      switch
         04 00 00 00             count = 4
         02 00 00 00             case 0 → end + 2
         08 00 00 00             case 1 → end + 8
         0E 00 00 00             case 2 → end + 14
         14 00 00 00             case 3 → end + 20
                                 end = 0x01 + 1 + 4 + 4*4 = 0x16
IL_0016: 2B 18                   br.s IL_0030   (default: value out of 0..3)
IL_0018: 72 01 00 00 70  ldstr "zero"  // line 30
IL_001D: 2A              ret
IL_001E: 72 0B 00 00 70  ldstr "one"   // line 31
...
IL_0030: 72 27 00 00 70  ldstr "many"  // line 34
IL_0035: 2A              ret
```

Every displacement is relative to the end of the **entire** instruction
(`0x16`), not to the end of its own 4-byte slot. Displacements are always 32
bits, so a `switch` never needs widening. Its size (5 + 4n) never changes. Its
targets must still be remapped. When the selector is out of range, `switch`
falls through, so the instruction after it is an implicit extra target.

## 5. Exception handling

### 5.1 The extra data section

When the fat header has MoreSects (`0x08`), one or more *data sections* follow
the code. Each starts on a 4-byte boundary, **counted from the start of the
method body**. Because fat bodies are themselves 4-aligned, this is the same as
4-aligned RVAs:

```text
section header byte (Kind):
  bits 0-5  CorILMethod_Sect_KindMask: 1 = EHTable (2 = OptILTable, unused)
  bit  6    CorILMethod_Sect_FatFormat (0x40)
  bit  7    CorILMethod_Sect_MoreSects (0x80): another section follows

small: Kind(1) DataSize(1) Reserved(2)          clauses of 12 bytes
fat:   Kind(1) DataSize(3, little-endian)       clauses of 24 bytes
DataSize includes the 4-byte section header itself.
```

In practice there is exactly one section, an EH table. SRM's reader
(`MethodBodyBlock.Create`) reads one section and ignores `0x80`.

### 5.2 Small and fat clauses, annotated from `ParseOr`

`ParseOr` has `try`/`catch`/`finally`. C# lowers that to **two** clauses: a
`try/catch` nested inside a `try/finally`.

```text
$ xxd -s 0x2D0 -l 68 Samples.dll
000002d0: 1b30 0100 1b00 0000 0200 0011 0228 1f00
000002e0: 000a 0ade 1026 150a de0b 7231 0000 7028
000002f0: 2000 000a dc06 2a00 011c 0000 0000 0000
00000300: 0909 0005 1200 0001 0200 0000 0e0e 000b
00000310: 0000 0000

header 1B 30: fat, MoreSects, InitLocals; MaxStack 1; CodeSize 0x1B = 27; locals 0x11000002

IL_0000: 02                ldarg.0                 // line 42
IL_0001: 28 1F 00 00 0A    call Int32::Parse
IL_0006: 0A                stloc.0
IL_0007: DE 10             leave.s IL_0019         try body exits only via leave
IL_0009: 26                pop                     // line 44  catch entry: drop the exception object
IL_000A: 15                ldc.i4.m1               // line 46
IL_000B: 0A                stloc.0
IL_000C: DE 0B             leave.s IL_0019
IL_000E: 72 31 00 00 70    ldstr "done"            // line 50  finally
IL_0013: 28 20 00 00 0A    call Console::WriteLine
IL_0018: DC                endfinally              // line 51
IL_0019: 06                ldloc.0                 // line 52
IL_001A: 2A                ret

code ends at body+12+27 = 0x2F7 → 1 byte of padding (00) → section at 0x2F8

01            Kind = EHTable, small (no 0x40)
1C            DataSize = 28 = 4 + 2×12
00 00         reserved
── clause 1 (12 bytes) ──
00 00         Flags          = 0 COR_ILEXCEPTION_CLAUSE_NONE (typed catch)
00 00         TryOffset      = 0x0000
09            TryLength      = 9          → try     [0x00, 0x09)
09 00         HandlerOffset  = 0x0009
05            HandlerLength  = 5          → handler [0x09, 0x0E)
12 00 00 01   ClassToken     = 0x01000012 TypeRef System.FormatException
── clause 2 ──
02 00         Flags          = 2 FINALLY
00 00         TryOffset      = 0
0E            TryLength      = 14         → try     [0x00, 0x0E) covers try+catch
0E 00         HandlerOffset  = 0x000E
0B            HandlerLength  = 11         → handler [0x0E, 0x19)
00 00 00 00   (unused for finally)
```

| Clause field | Small | Fat |
| --- | --- | --- |
| Flags | u16 | u32 |
| TryOffset | u16 | u32 |
| TryLength | **u8** | u32 |
| HandlerOffset | u16 | u32 |
| HandlerLength | **u8** | u32 |
| ClassToken / FilterOffset | u32 | u32 |
| Size | 12 | 24 |

The clause kinds (`corhdr.h`, `CorExceptionFlag`) are `0` catch (typed), `1`
filter, `2` finally and `4` fault. The bits `0x08` (duplicated, deprecated) and
`0x10`/`0x20` (same-try, R2R-only) are runtime-internal and should never appear
in IL you read from disk.

One table can be small only if **every** clause fits (offsets ≤ `0xFFFF`,
lengths ≤ `0xFF`) and there are at most 20 clauses: `(255 − 4) / 12 = 20`, as
SRM's `MaxSmallExceptionRegions` says. Otherwise the whole table is fat, with a
3-byte DataSize, up to `(0xFFFFFF − 4) / 24` clauses.

### 5.3 Filter clauses

```text
Ch3.Filtered:  catch (Exception e) when (e.Message.Length > 3)

IL_0000: 02 28 1F 00 00 0A 0A     ldarg.0; call Parse; stloc.0         // line 58
IL_0007: DE 24                    leave.s IL_002D
── filter block: [FilterOffset, HandlerOffset) = [0x09, 0x27) ──
IL_0009: 75 2E 00 00 01           isinst Exception      // hidden; stack = [exception]
IL_000E: 25 2D 04                 dup; brtrue.s IL_0015
IL_0011: 26 16 2B 10              pop; ldc.i4.0; br.s IL_0025          (not an Exception → 0)
IL_0015: 6F 21 00 00 0A           callvirt get_Message                 // line 60
IL_001A: 6F 22 00 00 0A           callvirt get_Length
IL_001F: 19 FE 02                 ldc.i4.3; cgt
IL_0022: 16 FE 03                 ldc.i4.0; cgt.un                     (normalize to 0/1)
IL_0025: FE 11                    endfilter                            pops the 0/1 verdict
── handler [0x27, 0x2D) ──
IL_0027: 26                       pop                   // hidden
IL_0028: 1F FE 0A                 ldc.i4.s -2; stloc.0                 // line 62
IL_002B: DE 00                    leave.s IL_002D
IL_002D: 06 2A                    ldloc.0; ret                         // line 64

section: 01 10 00 00 | 01 00  00 00  09  27 00  06  09 00 00 00
                       │      │      │   │      │   └ FilterOffset = 0x09
                       │      │      │   │      └ HandlerLength 6
                       │      │      │   └ HandlerOffset 0x27
                       │      │      └ TryLength 9
                       │      └ TryOffset 0
                       └ Flags 1 = FILTER
```

There is **no filter-length field**. The filter block runs from FilterOffset up
to HandlerOffset, so the handler must come straight after the filter. A
rewriter that inserts a probe inside the filter moves HandlerOffset, and that
implicitly lengthens the filter. That is correct, but only if the probe was
placed before `endfilter`, never after it.

### 5.4 `finally` versus `fault`

A `finally` runs on every exit; a `fault` runs only when an exception passes
through. Both end with byte `0xDC`, which `opcode.def` names `endfinally` and
aliases as `endfault` (`OPALIAS(CEE_ENDFAULT, "endfault", CEE_ENDFINALLY)`).
C# has no `fault` keyword, but Roslyn emits fault clauses in iterator
`MoveNext` methods that contain a `try`/`finally`. Our `Faults.dll`:

```csharp
public static IEnumerable<int> Doubled(IEnumerable<int> xs)
{   foreach (var x in xs) yield return x * 2;   }
```

```text
<Doubled>d__0::MoveNext  (fat, 131 bytes of code, 1 byte of padding)
EH section: 01 10 00 00 | 04 00 00 00 7A 7A 00 07 00 00 00 00
                          └Flags 4 = FAULT; try [0x00,0x7A) handler [0x7A,0x81)
IL_007A: 02                  ldarg.0                       // hidden
IL_007B: 28 03 00 00 06      call <Doubled>d__0::System.IDisposable.Dispose
IL_0080: DC                  endfinally (= endfault)
```

The `foreach`'s logical `finally` (dispose the source enumerator) cannot be a
real `finally` here. A `yield return` leaves `MoveNext` *normally* in the middle
of the loop, and a `finally` would dispose the enumerator every time. Roslyn
therefore splits it: a `fault` for the exceptional path, plus explicit calls to
`<>m__Finally1` on the normal exit paths. Scanning every
`Microsoft.NETCore.App` 9.0.17 assembly found fault clauses in the same
places. All 27 in `System.Linq` are in iterator `MoveNext` methods
(``<CastIterator>d__75`1``, ``<AggregateByIterator>d__84`3``, …), and all 3 in CoreLib
are in iterator `MoveNext` methods too.

### 5.5 How clauses nest

ECMA-335 II.19 requires the clause list to be ordered **inner before outer**.
Two clauses' ranges must either be disjoint or properly nested. They must never
partly overlap. A handler block may not overlap its own try block. `ParseOr` and
the async `MoveNext` in section 7.6 both list the inner `catch` first. A
rewriter that remaps offsets one-to-one keeps the order, and it must not
re-sort the clauses.

### 5.6 What goes wrong if…

| Mistake | Effect |
| --- | --- |
| Start the EH section right after the code, unaligned | The runtime reads the padding byte as Kind. SRM throws `InvalidSehHeader`. |
| Keep a small table after the try grows past 255 bytes | `TryLength` is a `u8` and silently wraps. That changes which code is protected: an exception escapes, or a handler catches what it shouldn't. |
| Re-sort clauses by offset | The outer `try` is searched first, so the inner `catch` is never found. |
| Treat a filter's end as "next clause" | The filter has no length. Its end is HandlerOffset. |

## 6. Verification rules a rewriter must keep

The JIT does not run the full ECMA verifier, but it rejects malformed IL with
`InvalidProgramException`, and `ILVerify` reports the precise rule. Each rule
below comes with a probe placement that breaks it. For the ones marked
**observed**, we built the broken assembly and ran it (section 7.11).

| # | Rule | Source | What breaks it in a rewriter |
| --- | --- | --- | --- |
| R1 | **Stack depth must agree at every join.** Every path into an instruction must arrive with the same depth (and compatible types). | III.1.7 | A probe that leaves a value on the stack (an unbalanced probe), or one that is placed on only one of the paths into a join. |
| R2 | The depth never exceeds MaxStack. | III.1.7.4 | Adding a probe without raising MaxStack. **Observed**: `InvalidProgramException`; ILVerify reports `StackOverflow`. |
| R3 | **No branch into or out of a protected region except** the first instruction of a `try` (by fallthrough or branch), and leaving only via `leave`/`leave.s` (or `throw`/`rethrow`, and `endfinally`/`endfilter` from handlers). | II.19; III (`leave`) | Remapping a branch to the probe that sits *before* the try instead of inside it, or the reverse. |
| R4 | **The stack is empty on entry to a `try`**. A `catch` or filter handler starts with exactly one item (the exception object). A `finally` or `fault` starts empty. | I.12.4.2, II.19 | Inserting a probe that pushes a value which stays on the stack across a try start. |
| R5 | **`tail.` must be immediately followed by `call`/`callvirt`/`calli`, which must be immediately followed by `ret`.** | III.2.4 | An "exit probe" before every `ret`. **Observed**: ILVerify `TailRet` "tail.call may only be followed by ret"; `InvalidProgramException`. |
| R6 | **`constrained.` must be immediately followed by `callvirt`** (or `call`/`ldftn` for static virtuals). | III.2.1 and the Augments | Inserting between the prefix and the call. **Observed**: ILVerify `Constrained` "Missing callvirt following constrained prefix". |
| R7 | **Nothing between any prefix and its instruction.** Branches may not target the instruction after a prefix; target the prefix instead. | III.2 | Probing "before every instruction" naively. **Observed** for `tail.`: ILVerify `TailCall` "Missing call/callvirt/calli". |
| R8 | **Branch targets must be instruction boundaries.** | III.1.7.2 | A short branch whose displacement overflowed and was truncated. **Observed**: ILVerify `BadJumpTarget` "Branch / Leave into the middle of an instruction". |
| R9 | **EH offsets must cover the same instructions as before.** | II.19 | Forgetting to remap clauses. **Observed**: ILVerify `StackUnderflow` (the handler now starts in the middle of the try body, where `pop` has nothing to pop). |

Two points about R1 deserve emphasis:

- **The ECMA "backward branch constraint" (III.1.7.5) is officially gone.**
  `Ecma-335-Augments.md` deletes it: "These constraints were not enforced by any
  mainstream .NET runtime and they are not respected by .NET compilers. It means
  that it is not possible to infer the exact state of the evaluation stack at
  every instruction with a single forward-pass." To compute stack depth you
  need a worklist algorithm, not a linear scan.
- **Non-empty stacks at joins are real.** The F# `task { }` state machine
  (`fetchTask@59::MoveNext`, Release) contains:

  ```text
  IL_0053: 17        ldc.i4.1     // hidden      ┐ path A pushes 1 value
  IL_0054: 00        nop
  IL_0055: 2B 09     br.s IL_0060                ┘
  IL_0057: 02 17 7D ...  ldarg.0; ldc.i4.1; stfld ResumptionPoint
  IL_005E: 16        ldc.i4.0                    ┐ path B pushes 1 value
  IL_005F: 00        nop                         ┘
  IL_0060: 13 05     stloc.s 5    // hidden      ← join with depth 1
  ```

  Both arriving paths carry one value, so the depth agrees. A probe placed at
  `IL_0060` is legal *only* if it is stack-neutral, and MaxStack must allow
  1 + the probe's own depth.

## 7. Inserting a probe, worked on real methods

### 7.1 The experiment rig

The scratch rewriter does what a real coverage tool must do, minus metadata
editing:

1. Read the method's sequence points from the portable PDB. Take each visible
   (non-hidden) sequence point offset as a probe site. Chapter 5 explains why
   this is the right choice.
2. Decode the body (header, all opcodes from `opcode.def`, EH clauses).
3. Insert a probe before the instruction at each site. The probe refers to
   `Probe.Hits` and `Probe.Hit`, which already exist in the sample assembly,
   so no metadata needs to be added.
4. Lay the code out, widen short branches to a fixpoint, and re-emit it.
5. Remap the EH clauses, recompute MaxStack, choose a tiny or fat header and a
   small or fat EH table.
6. Append the new body to the end of the last section (`.reloc`), grow that
   section's VirtualSize, SizeOfRawData and the image's SizeOfImage, and
   overwrite the 4-byte RVA in the MethodDef row.

The rewritten assemblies pass `ILVerify` (the only error is the pre-existing,
expected `Unverifiable` on a `localloc` in `StackSum`) and they run. Every
`hits` count below is the real counter value after the run.

### 7.2 The one rule that makes remapping consistent

> **A probe belongs to the instruction it precedes.** Build a map
> `new(old) = offset of the first byte emitted for old offset`, which is the
> probe's first byte when there is a probe there. Use that single map for every
> branch target, every `switch` target, and every EH start, end and filter
> offset.

Consequences, all of which are what coverage needs:

- A branch to a line's first instruction now lands on that line's probe, so
  each arrival is counted, not just fallthroughs.
- A probe at a try start lands *inside* the try (TryOffset maps to the probe).
- A probe at a handler start lands inside the handler. The previous try's end
  (`TryOffset + TryLength`, the same old offset) maps to the same new offset,
  so the probe is not inside the try as well.
- A probe at a filter start lands inside the filter.
- `TryEnd == CodeSize` (a region that runs to the end of the method) maps to
  the new code size.

### 7.3 Worked: `Ch3.Add`, tiny stays tiny

```text
before: 12 | 02 03 58 2A                                   (tiny, 4 bytes)
after:  66 | 7E 01 00 00 04                ldsfld int32[] Probe::Hits
             20 00 00 00 00                ldc.i4 0          (probe id)
             8F 31 00 00 01                ldelema [System.Runtime]System.Int32
             28 1E 00 00 0A                call int32 Interlocked::Increment(int32&)
             26                            pop
             02 03 58 2A                   original code
        66 = (25 << 2) | 2 → tiny, 25 bytes of code
```

The code size is 25 (< 64), the computed max stack is 2 (≤ 8), and there are
no locals and no EH, so the header stays tiny. Nothing had to be remapped
because `Add` has no branches.

### 7.4 Worked: `Ch3.ParseOr`, remapping EH

Six probes (lines 42, 44, 46, 50, 51 and 52) grow the code from 27 to 153
bytes:

| Clause | Old try | New try | Old handler | New handler |
| --- | --- | --- | --- | --- |
| catch FormatException | [0x00, 0x09) | [0x00, 0x1E) | [0x09, 0x0E) | [0x1E, 0x4D) |
| finally | [0x00, 0x0E) | [0x00, 0x4D) | [0x0E, 0x19) | [0x4D, 0x82) |

- The line-42 probe at offset 0 is the first instruction of both trys, so it
  is protected, exactly as the original `ldarg.0` was.
- The line-44 probe sits at the catch handler's start. The stack there is
  `[exception]`, depth 1. The probe needs 2 more slots, so **MaxStack rises from
  1 to 3**.
- `leave.s` displacements change (`DE 10` becomes `DE 64`) but still fit in a
  byte.

Result: `ParseOr("12") = 12` and `ParseOr("x") = -1`. Hits: line 42 ×2, line 44
×1, line 46 ×1, line 50 ×2 (the `finally` runs on both paths), line 51 ×2, line 52 ×2.

### 7.5 Worked: `Ch3.Long`, widening

21 probes in a 135-byte body:

```text
Samples.Ch3::Long: old fat code=135 max=3 -> fat code=582 max=3 probes=21
   widened: br.s  at old 0x05: needs +479
            blt.s at old 0x83: needs -504
new: ... 16 0B 38 DF 01 00 00 ...     stloc.1; br +0x1DF (479)
```

The arithmetic checks out: 135 + 21×21 = 576 bytes, plus 3 bytes for each of
the 2 widened branches, gives 582. `Long(1000)` still returns `43570816`, and
each loop-body line probe counted exactly 1000.

#### Why widening cascades, and the fixpoint

Widening a branch adds 3 bytes (2 becomes 5). Those 3 bytes sit between every
other branch that *spans* the widened instruction, so a branch that fitted
before can stop fitting. That is a cascade. It happened for real in
`Shapes.Describe` (a C# switch expression, 201 bytes) with 10-byte probes at
its 10 sequence points:

```text
round 1: 0x27 brfalse.s → disp 117   ok
         0x49 brfalse.s → disp 127   ok (exactly the limit!)
         0x29 br.s 134, 0x53 br.s 136, 0x57 brfalse.s 163, 0x59 br.s 180,
         0x67 br.s 163, 0x7E br.s 130          → widen these 6
round 2: 0x27 brfalse.s → disp 135   ← now too far (6 widenings × 3 bytes inside its span)
         0x49 brfalse.s → disp 142   ← now too far
round 3: nothing changes → done
```

The algorithm:

```text
long_form[b] = (b is already a long branch)          for every branch b
repeat
    lay out:  pos = 0
              for each old instruction i:
                  new(i.offset) = pos
                  pos += probe_size(i.offset) + encoded_size(i, long_form)
              new(code_size) = pos
    changed = false
    for each short branch b not yet long:
        d = new(target(b)) − (new(b.offset) + probe_size(b.offset) + 2)
        if d < −128 or d > 127: long_form[b] = true; changed = true
until not changed
emit with the final layout
```

The loop **terminates** because branches only ever grow. Each round turns at
least one short branch long, so there are at most as many rounds as short
branches. **Never shrink** a branch inside this loop. If a branch could grow and
shrink, it could oscillate. If you want the minimum size, run a separate
shrinking pass afterwards, also to a fixpoint. SRM's own `ControlFlowBuilder`
refuses to do any of this: its comment says an optimal algorithm "would be
rather complex (something like: calculate topological ordering of crossing
branch instructions and then use fixed point to eliminate cycles)". It simply
throws `DistanceBetweenInstructionAndLabelTooBig`. A coverage tool cannot
throw, so it needs this loop.

The simplest correct alternative is to **make every branch long**. That costs
3 bytes per short branch and needs no fixpoint. It is a reasonable first
version, but it makes bodies bigger, which can push tiny headers to fat and
small EH tables to fat.

### 7.6 Worked: the C# async `MoveNext`, EH plus widening

`Shapes.FetchAsync` (an `await`, an `if`, and an `await` inside a
`try`/`catch`) compiles to a `MoveNext` of 285 bytes with **two** clauses:

```text
EH Catch InvalidOperationException: try [0x81,0xEA) handler [0xEA,0xEF)   ← the user's try/catch
EH Catch Exception:                 try [0x07,0xEF) handler [0xEF,0x108)  ← compiler's catch-all
IL_000C: 2E 72        beq.s  IL_0080     disp +114 (state 1 → resume inside the try)
IL_0041: DD D6 00 00 00  leave IL_011C   (already long)
IL_00BB: DE 5F        leave.s IL_011C    disp +95
```

With 8 probes (21 bytes each):

```text
<FetchAsync>d__10::MoveNext: old fat code=285 max=3 -> fat code=459 max=3 probes=8
   widened: beq.s   at 0x0C needs +177
            leave.s at 0xBB needs +179          (DE → DD: not "+13")
   EH Catch: try [0x81,0xEA) -> [0xC3,0x159)  handler [0xEA,0xEF) -> [0x159,0x188)
   EH Catch: try [0x07,0xEF) -> [0x07,0x188)  handler [0xEF,0x108) -> [0x188,0x1A1)
```

`FetchAsync(3) = 6` and `FetchAsync(-4) = 4` both still work. The probe hits
are: line 22 ×2, line 23 ×2, line 24 ×1, line 27 ×1, line 28 ×1, catch lines
30 and 32 ×0, and the closing brace (line 34) ×2. Chapter 5 dissects this
method line by line.

The clause table did **not** stay small. The input table was small
(`01 1C 00 00`, two 12-byte clauses). After rewriting, the user's try length is
`0x159 − 0xC3 = 150`, which still fits, but the compiler's outer try is
`0x188 − 0x07 = 385` bytes, which does not fit in a `u8`. So the rewriter
emitted a fat table for both clauses: `41 34 00 00` (DataSize 0x34 = 4 + 2×24)
followed by 24-byte clauses. Check the "small fits" condition on *every* clause
after remapping. Never copy the input's format.

The F# `task { }` state machine is a sharper example of the same thing. Its
single clause has `TryLength = 0xED` (237), which is already close to 255. Four
`call Hit` probes (10 bytes each) push it to 277, so the table must be fat:

```text
before: 01 10 00 00 | 00 00 19 00 ED 06 01 0C 01 00 00 01            (small)
after:  41 1C 00 00 | 00 00 00 00 19 00 00 00 15 01 00 00
                      2E 01 00 00 0C 00 00 00 01 00 00 01            (fat: 0x41, DataSize 0x00001C)
```

### 7.7 Worked: tiny becomes fat, and tiny stays tiny

| Method | Before | After | Why |
| --- | --- | --- | --- |
| `Ch3.Name` | tiny, 54 bytes | **fat**, 159 bytes, flags `0x03` (no InitLocals), MaxStack 2 | code ≥ 64 |
| `Shapes.Hidden` | tiny, 6 bytes | tiny, 48 bytes, header `C2` | 48 < 64 and max stack 3 ≤ 8 |
| F# `isEven` | tiny, 17 bytes | tiny, 47 bytes (3 `call` probes) | |

When a body has to become fat, write `FatFormat | (3 << 12)` and **do not set
InitLocals**, to keep tiny semantics. Set LocalVarSigTok to 0 (unless you are
adding locals), MaxStack to the computed value, and MoreSects to 0. Then align
the body to 4 bytes.

The tiny-to-fat switch is also forced if you **add a local** (for example a
probe that caches `Hits` in a local), if MaxStack rises above 8, or if you add
an EH clause.

### 7.8 Recomputing MaxStack

The rule: `new_max = max(old_max, max over probe sites s of depth(s) + probe_depth)`.

`depth(s)` is the stack depth just before the original instruction at `s`. You
get it from a worklist pass over the *original* code:

```text
seed: (0, depth 0); for each clause: (try_start, 0),
      (handler_start, 1 if catch/filter else 0), (filter_start, 1)
pop (offset, d); if already seen, check equal (else the input is invalid); else record it
walk forward: d = d − pops(i) + pushes(i)
  call/callvirt: pops = params + (1 if HASTHIS); pushes = (ret != void)
  newobj: pops = params; pushes 1
  calli: pops = params + HASTHIS + 1 (the function pointer)
  leave/leave.s: successor's depth is 0
  branches: push (target, d) for each target; stop after br/leave/ret/throw/rethrow/endfinally/endfilter/jmp
```

You must decode the callee signatures for `call`/`callvirt`/`newobj`/`calli`:
the calling-convention byte, the generic-parameter count if `0x10`, the
parameter count, and whether the return type is `void` after any custom
modifiers. That is the only metadata the depth pass needs.

Why not just add the probe's depth to the old MaxStack? You can. It is always
safe, and an over-estimate only costs a little stack. But for a tiny body the
"old MaxStack" is an implied 8, so the sum would be 10, which forces a fat
header for nothing. `Shapes.Hidden` shows why the depth at the site matters.
In Release, Roslyn keeps `b` on the stack, so the sequence point for
`return b;` (line 106) is at the `ret`, with **depth 1**:

```text
IL_0000: 02 17 58      ldarg.0; ldc.i4.1; add     // line 102   depth after: 1
IL_0003: 18 5A         ldc.i4.2; mul              // hidden     depth 1 on entry
IL_0005: 2A            ret                        // line 106   depth 1 on entry
```

The probe there needs 1 + 2 = 3, the computed max. Compilers' own MaxStack is
sometimes generous. The F# `task` `MoveNext` declares 5 when the real maximum
is 3, so keeping `max(old, …)` preserves whatever the compiler chose.

**What goes wrong if MaxStack is too small:** CoreCLR enforces it.
`ParseOr`, rewritten with MaxStack left at 1, throws
`InvalidProgramException: Common Language Runtime detected an invalid
program` on the first call, and ILVerify reports `[StackOverflow] … Stack
overflow`.

### 7.9 Which instructions shift

Everything after the first probe moves, but only these encoded values need
rewriting:

| What | Rewrite? |
| --- | --- |
| Short and long branch displacements (including `leave`/`leave.s`) | Yes, when source or target moved relative to each other |
| `switch` displacements | Yes, all of them, relative to the switch's new end |
| EH TryOffset/Length, HandlerOffset/Length, FilterOffset | Yes |
| Tokens, constants, local indexes | No |
| `ldftn`/`ldvirtftn` | No (they hold tokens, not offsets) |
| The PDB's sequence-point offsets, local scopes, async step info | Yes, in the PDB. This is the same offset map applied to a different file (chapter 4) |
| A header's CodeSize, MaxStack, flags | Yes |

### 7.10 Alignment checklist

- A fat body starts on a 4-byte boundary of the RVA space (II.25.4.3).
- The EH section starts on a 4-byte boundary after the code: pad with
  `(4 − (header + codesize) % 4) % 4` zero bytes. `ParseOr` needs 1 byte,
  `FetchAsync`'s `MoveNext` 3, and F# `readFirst` 0.
- Tiny bodies need no alignment.
- Separately, `RuntimeHelpers.CreateSpan<T>` requires FieldRVA data to stay
  naturally aligned. The Augments' "Rules for IL Rewriters" section says a
  rewriter that moves `.data`/FieldRVA blobs must preserve their alignment.
  A probe inserter that only appends method bodies doesn't move FieldRVA data,
  but a tool that rebuilds the whole `.text` section does.

### 7.11 Negative controls (each was built and run)

| Experiment | ILVerify | Runtime |
| --- | --- | --- |
| Probe between `constrained.` and `callvirt` (`Show<T>`) | `Constrained`: "Missing callvirt following constrained prefix"; `StackUnexpected` | `InvalidProgramException` |
| MaxStack not raised (`ParseOr`) | `StackOverflow` | `InvalidProgramException` |
| Short branches truncated instead of widened (`Long`) | `BadJumpTarget`: "Branch / Leave into the middle of an instruction" | `InvalidProgramException` (a truncation can also land on a *valid* boundary and silently change control flow) |
| EH clauses not remapped (`ParseOr`) | `StackUnderflow` | `InvalidProgramException` |
| F# `isEven`: probe between `tail.` and `call` | `TailCall`: "Missing call/callvirt/calli" | `InvalidProgramException` |
| F# `isEven`: probe between `tail. call` and `ret` | `TailRet`: "tail.call may only be followed by ret" | `InvalidProgramException` |
| F# `isEven`: `tail.` **removed**, probes otherwise fine | **"All Classes and Methods … Verified."** | **`Stack overflow.`** process crash at `isEven 10000000` |
| F# `isEven`/`isOdd`: probes at sequence points, i.e. *before* `tail.` (correct) | Verified | `isEven 10000000 = true`; `isEven`'s `if` probe counted 5,000,001, each recursive-call probe 5,000,000 |

The second-to-last row is the most important lesson in this chapter:
**verification is necessary, not sufficient.** Dropping `tail.` produces
perfectly verifiable IL that crashes the process on deep recursion, which the
original program handled. A coverage tool must preserve `tail.`. That means
probes go *before* the prefix and nothing is ever placed between the call and
the `ret`.

## 8. Probe sequences compared

All sizes use `ldc.i4` with a 4-byte id. For ids below 128, `ldc.i4.s` saves 3
bytes. "Depth" is the extra stack depth the probe needs above whatever is
already on the stack.

| Probe | Bytes | Size | Depth | Counts? | Thread-safe |
| --- | --- | --- | --- | --- | --- |
| **A. Interlocked**: `ldsfld int32[] Hits; ldc.i4 N; ldelema int32; call Interlocked.Increment(int32&); pop` | `7E tt tt tt tt 20 nn nn nn nn 8F tt tt tt tt 28 tt tt tt tt 26` | 21 (18) | +2 | exact | yes |
| **B1. Non-atomic, `ldelema` form**: `ldsfld; ldc.i4 N; ldelema int32; dup; ldind.i4; ldc.i4.1; add; stind.i4` | `7E… 20… 8F… 25 4A 17 58 54` | 20 (17) | +3 | lossy | no: lost updates |
| **B2. Non-atomic, `ldelem`/`stelem` form**: `ldsfld; ldc.i4 N; ldsfld; ldc.i4 N; ldelem.i4; ldc.i4.1; add; stelem.i4` | `7E… 20… 7E… 20… 94 17 58 9E` | 24 (18) | +4 | lossy | no |
| **C. Call**: `ldc.i4 N; call void Probe::Hit(int32)` | `20 nn nn nn nn 28 tt tt tt tt` | 10 (7) | +1 | whatever `Hit` does | whatever `Hit` does |
| **D. Flag**: `ldsfld; ldc.i4 N; ldc.i4.1; stelem.i4` | `7E… 20… 17 9E` | 12 (9) | +3 | hit or not | yes (every racing writer stores the same value) |
| **E. Test-then-flag**: `ldsfld; ldc.i4 N; ldelem.i4; brtrue.s +12; <D>` | | 25 (19) | +2 | hit or not | yes |

Stack effect walk-through for A: `[]` → `[int32[]]` → `[int32[], int32]` →
`[int32&]` → `[int32]` → `[]`. The probe is balanced, so it can go anywhere a
stack-neutral sequence can go, including at joins with a non-empty stack (if
MaxStack allows).

### 8.1 Measured cost in a hot loop

`Ch3.SumTo(n)` rewritten with each probe at its 6 sequence points (3 run on
every iteration). Single thread: 200 M iterations, best of 3. Four threads:
20 M iterations each, all incrementing the same counters. This is a 4-vCPU VM
shared with other work, so the numbers are noisy. Two full runs are shown as
ranges:

| Variant | ns/iteration, 1 thread | ns/iteration/thread, 4 threads | Per-iteration probe count after 4 threads (expected 80 M) |
| --- | --- | --- | --- |
| no probes | 0.82–0.84 | 3.7–4.1 | – |
| A. Interlocked | 24–40 | 126–171 | 100 % |
| B1. non-atomic | 1.73–1.75 | 5.8–6.9 | **90.2 %** in one run, 100 % in the other (run-dependent) |
| C. call `Hit` (body = A) | 19–23 | 153–158 | 100 % |
| D. flag | 0.64–1.84 | 4.2–10.7 | 1 (by design) |
| E. test-then-flag | 1.1–1.7 | 6.0–9.0 | 1 (by design) |

How to read this:

- **Atomic increments cost about 25–45× in a tight loop**, and much more under
  contention. All four threads hammer the same cache line, so each `lock xadd`
  waits for exclusive ownership of the line. Test runners run tests in
  parallel, and a hot helper called from every test makes this contention real.
- **C costs the same as A** because the JIT inlined the tiny `Probe.Hit`. The
  call form is smaller in IL (10 bytes instead of 21, which helps with branch
  widening and tiny headers) and lets the runtime library choose the counting
  strategy, but it is not cheaper unless `Hit` itself is cheaper.
- **Non-atomic increments lose counts** under concurrency. We saw a 10 % loss.
  Lost increments can't make a hit line read as unhit (a line hit at least once
  ends ≥ 1 in practice), but exact hit counts become meaningless.
- **For line coverage, a flag is enough** and is nearly free. Writes that race
  all store `1`, so there is no lost information. E avoids even the store after
  the first hit, so the cache line stays shared and readable by all cores.
- A design that wants exact counts *and* speed uses per-thread counter arrays
  (`[ThreadStatic]` or a thread-indexed slab), summed at exit. That is a
  library decision hidden behind form C.

Whatever the form, **a probe must never throw**. Probes run inside users'
`try` blocks, including the compiler's catch-all in every async `MoveNext`. An
`IndexOutOfRangeException` or `NullReferenceException` from a probe is caught
by user code and silently changes program behaviour (for example, a `Task`
that faults instead of completing). Size the arrays at instrumentation time.
Initialize them before any probe can run (a static constructor on the
probe-holder type, or a module initializer), and never let probe ids exceed
the array length.

## 9. What the repository's decoders get wrong

`code/packages/python/clr-bytecode-disassembler` and
`code/packages/python/clr-pe-file` were run on every sample assembly. They
decode **none** of the SDK-built assemblies, so they cannot serve as the base of
a coverage tool without major work. Concrete defects, with locations:

| # | Where | Defect | Evidence |
| --- | --- | --- | --- |
| 1 | `clr_bytecode_disassembler/disassembler.py:47-48` | `0x01` is decoded as `ldnull`. `0x01` is `break`; `ldnull` is `0x14` (opcode.def). Real `ldnull` bytes are rejected. | `Plain.dll` (non-generic subset of `Ch3`): "Unknown CLR opcode 0x14" |
| 2 | `disassembler.py:100-106` | `call` resolves any non-`0x06` token as a MemberRef. MethodSpec (`0x2B`) tokens, used for every generic method instantiation, raise `KeyError`. | `Enumerable.Count<int>` is `call 0x2B000002` in `Samples.dll` |
| 3 | `disassembler.py:184-187` | `callvirt` always resolves as MemberRef. Calls to virtual methods defined in the same assembly (`0x06…`) and generic virtuals (`0x2B…`) raise. | `callvirt 0x0600001A Point::Equals` in `Samples.dll` |
| 4 | `disassembler.py` (whole dispatch) | About 40 opcodes are handled. Everything else, including `leave`/`leave.s`, `switch`, `ldloca.s`/`ldarga.s`, the unsigned branches `0x34-0x37`/`0x41-0x44`, `neg`, `conv.*`, `endfinally` and every prefix, raises. It does not decode by operand type, and it does not read EH clauses at all. | 9 of 12 `Plain.dll` methods fail (`0xDE`, `0x45`, `0xFE 0x13`, `0x14`, `0x0F`, `0x6A`, `0x65`, `0x37`, `0xFE 0x05`) |
| 5 | `clr_pe_file/pe_file.py:700` | `rva_to_offset(row.rva)` runs for every MethodDef. Abstract/extern methods have RVA 0, so **one abstract method makes the whole file undecodable**. | `Plain2.dll` (adds `abstract int Sides()`): "RVA 0x0 does not map to any PE section" |
| 6 | `pe_file.py:813-815` (`_parse_method_signature`) | The `GENERIC` (`0x10`) calling-convention flag is ignored. The generic-parameter count is read as the parameter count, and the real parameter count is then parsed as the return type. This is silently wrong, not an error. | `Show<T>` signature `10 01 01 0E 1E 00` would decode as `void Show(string)` |
| 7 | `pe_file.py:838-892` (`_parse_type_name`) | No support for `BYREF 0x10`, `VAR 0x13`, `MVAR 0x1E`, `GENERICINST 0x15`, `PTR 0x0F`, `I`/`U 0x18/0x19`, `ARRAY 0x14`, `FNPTR 0x1B`, custom modifiers `0x1F/0x20`, `PINNED 0x45` or `TYPEDBYREF 0x16`. Member references and local signatures are decoded eagerly, so **one such signature anywhere aborts the whole file**. | `Samples.dll`/`Faults.dll`: "Unsupported CLR signature element type 0x13"; `FsSamples.dll`: 0x1e; `Unsafe.dll`: 0x10 |
| 8 | `pe_file.py:761-786` (`_read_method_body_header`) | The fat header's MoreSects flag is not recorded, EH sections are never parsed, and the size nibble (must be 3) is not validated. | Reading only |
| 9 | `pe_file.py:259-265` (`rva_to_offset`) | The section range uses `max(virtual_size, raw_size)`. An RVA in the zero-filled tail (VirtualSize > SizeOfRawData) maps into the *next* section's file bytes instead of reading as zeros or failing. | Reading only |

Items 5–7 are chapter 2 territory, but they block every use of the
disassembler, so they are recorded here too.

## 10. Exercises

1. **Decode by hand.** A body starts `3E 02 73 6A 00 00 06 03 FE 14 28 0C 00 00 2B 2A`.
   What kind of header is it, how long is the code, and what are the
   instructions?
2. **Offsets.** In `Ch3.Name`, the `switch` is at `IL_0001` with count 4. What
   absolute offset does displacement `0x0E` refer to? Why is it not
   `0x0D + 0x0E`?
3. **Widening.** A `brtrue.s` at old offset 0x10 targets old offset 0x80. Probes
   of 21 bytes are inserted at old offsets 0x20, 0x40 and 0x60. Does it still
   fit? What if one more 3-byte widening happens between 0x12 and 0x80?
4. **EH format.** A small clause has TryOffset 0x0100, TryLength 0xF0 and
   HandlerOffset 0x01F0. You insert one 21-byte probe inside the try. Can the
   table stay small?
5. **Filter.** Why can't a rewriter insert a probe *after* `endfilter` but
   before the handler's first instruction, and still say "the probe belongs to
   the filter"?
6. **MaxStack.** A tiny method has maximum real depth 7. You insert probe A at
   a site whose depth is 7. What MaxStack do you need, and which header?
7. **Tail calls.** Give two different probe placements that break a
   `tail. call … ret` sequence, and one that is safe.
8. **`leave` widening.** You need to widen `DE 5F`. What bytes do you emit?

### Answers

1. `3E` = `0011 1110b`: low bits `10b` (tiny), size `0x3E >> 2 = 15`. The code
   is `ldarg.0; newobj 0x0600006A; ldarg.1; tail. call 0x2B00000C; ret`. This is
   F# `addAll` (Release): a closure constructor, then a tail call to the
   generic `List.map` (a MethodSpec token).
2. The end of the switch is `0x01 + 1 + 4 + 4×4 = 0x16`, and `0x16 + 0x0E =
   0x24` ("two"). Every displacement is measured from the end of the whole
   instruction, not from the end of its own slot.
3. The old displacement is `0x80 − 0x12 = 110`. Three probes inside the span
   add 63, giving 173 > 127, so it must widen even before any cascade. (With
   only one probe inside the span, 110 + 21 = 131 would also not fit.) Each
   extra widening inside the span adds 3 more.
4. No. The new TryLength is `0xF0 + 21 = 0x105` > `0xFF`. The whole table must
   become fat (`0x41`, 24-byte clauses), even if the other clauses would fit.
5. The filter has no length field. Its end is HandlerOffset, so everything
   after `endfilter` and before the handler is unreachable dead space or, if
   you move HandlerOffset, part of the filter after its `endfilter`.
   Control never reaches it, so the probe would never count and could confuse
   verifiers.
6. 7 + 2 = 9 > 8. The tiny header cannot express it, so the body becomes fat
   with MaxStack 9 (InitLocals off).
7. Unsafe: (a) between `tail.` and `call` (rule R7); (b) between `call` and
   `ret`, for example an exit probe (R5). Safe: before `tail.` (and before any
   instruction that loads the call's arguments, if the probe is attributed to
   the line start).
8. `DD` followed by a 4-byte displacement recomputed from the new end of the
   instruction. The displacement is not `5F` and the opcode is not `DE + 13`.

## 11. Rewriter checklist

- [ ] Decode every opcode from a table generated from `opcode.def`. Decode by
      operand type, not one case per opcode. Reject `FE 19` (`no.`) and other
      unused codes explicitly.
- [ ] Treat a prefix chain plus its instruction as one unit. Never insert inside
      it, and never let a branch target the instruction after a prefix.
- [ ] Skip MethodDefs with RVA 0, and never instrument `[Intrinsic]` bodies.
- [ ] Parse tiny (`& 3 == 2`) and fat (`& 3 == 3`, size nibble 3) headers. Reject
      anything else.
- [ ] Read the EH section at the 4-aligned offset after the code. Support small
      and fat formats, and the `0x80` MoreSects bit in section headers.
- [ ] Build one offset map: `new(old) =` first byte emitted for `old`, probes
      included. Apply it to branches, all `switch` targets, and all EH fields,
      including FilterOffset and region ends.
- [ ] Widen short branches to a fixpoint. Never shrink inside the loop. Map
      `leave.s → leave` by name.
- [ ] Re-encode every `switch` displacement relative to its new end.
- [ ] Recompute the stack depth with a worklist (no single forward pass). Set
      MaxStack to `max(old, depth(site) + probe_depth)`.
- [ ] Choose the header afresh: tiny only if code < 64, MaxStack ≤ 8, no locals
      and no EH. When tiny becomes fat, leave InitLocals off.
- [ ] Preserve InitLocals exactly on fat bodies (`[SkipLocalsInit]` relies on it).
- [ ] Choose the EH format afresh. Small only if every clause fits and there are
      at most 20 clauses.
- [ ] Keep clause order (inner first). Do not sort.
- [ ] Align fat bodies and the EH section to 4 bytes.
- [ ] Never put anything between `tail. call` and `ret`. Never remove `tail.`.
- [ ] Make probes stack-neutral and non-throwing, with arrays allocated before
      first use.
- [ ] Rewrite the PDB's sequence points, scopes and async info with the same
      offset map.
- [ ] Verify each rewritten assembly with ILVerify, then run it. Neither check
      alone is enough (dropping `tail.` passed verification and crashed at
      runtime).
- [ ] Keep negative controls in the test suite: each row of section 7.11 must
      keep failing in the way shown.

## 12. Sources

- ECMA-335 6th edition: Partition II §19 (exception handling), §25.4
  (method header, data sections, EH clauses); Partition III §1.7 (verification
  constraints), §2 (prefixes), §3 (base instructions).
- dotnet/runtime `docs/design/specs/Ecma-335-Augments.md`: "Backward branch
  constraints" (deleted), "Rules for IL Rewriters" (FieldRVA alignment), the
  III.2.1 `constrained.` changes.
- dotnet/runtime `src/coreclr/inc/opcode.def` (opcode table; `0xFE 0x19` is
  `CEE_UNUSED69`; `endfault` is an alias of `endfinally`).
- dotnet/runtime `src/coreclr/inc/corhdr.h` (`CorILMethodFlags`,
  `CorILMethodSect`, `CorExceptionFlag`).
- dotnet/runtime `src/libraries/System.Reflection.Metadata/src/System/Reflection/Metadata/`:
  `Ecma335/Encoding/MethodBodyStreamEncoder.cs` (`SerializeHeader`, the
  tiny rule), `Ecma335/Encoding/ExceptionRegionEncoder.cs` (small/fat clause
  layout, `MaxSmallExceptionRegions`), `Ecma335/Encoding/ControlFlowBuilder.cs`
  (branch fix-ups, the refusal to auto-widen), `Ecma335/Encoding/InstructionEncoder.cs`
  (`Switch`, `Branch`), `IL/MethodBodyBlock.cs` (the reader).
- dotnet/fsharp `src/Compiler/CodeGen/IlxGen.fs` (`CanTailcall`, discussed in
  chapter 5).
