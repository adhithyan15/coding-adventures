<!-- learning-concepts: clr-pe-file, clr-bytecode-disassembler -->
# Chapter 4: Portable PDB And Sequence Points

Chapters 1 to 3 took a `.dll` apart: the PE/COFF container, the metadata
tables, and the IL inside each method body. None of that mentions a source
line. The runtime does not need one: it executes IL, not text.

Line numbers live in a second file, the **PDB** (Program DataBase). Debuggers
read it to put a breakpoint on line 17. Stack traces read it to print
`Calc.cs:line 17`. A coverage tool reads it for a more basic reason:

> **The PDB is the only place where the words "line 17" are defined.**
> A coverage tool that says "line 17 was not executed" is making a claim
> about the PDB, not about the source file.

This chapter reads a real Portable PDB byte by byte. It decodes a sequence
point blob by hand, compares what C# and F# emit for the same small program,
and then asks what a rewriter must change in the PDB after it inserts probes.

> **Analogy.** The DLL is a recording of a concert. The PDB is the
> programme booklet that says "track 3 starts at 4:12 and is the second
> movement". If you splice an advert into the recording, every timestamp
> after the splice is wrong. The music is still fine. The booklet now lies.

---

## 4.0 How To Follow Along

Every dump in this chapter comes from files built with .NET SDK 9.0.118
(Roslyn `4.12.0-3.25609.5`, the F# compiler that ships with that SDK) on
Linux x64, Debug configuration unless stated. The C# source is:

```text
 1  namespace Lab;
 2
 3  public static class Calc
 4  {
 5      public static int Abs(int x)
 6      {
 7          if (x < 0)
 8              return -x;
 9          return x;
10      }
11
12      public static int Sum3(int a, int b, int c)
13      {
14          int total = a
15              + b
16              + c;
17          int d = 1; int e = 2;
18          return total + d + e - 3;
19      }
20
21      public static string Sign(int x) => x > 0 ? "pos" : x < 0 ? ...
          ... "neg" : "zero";       (one line in the file; wrapped here)
22
23      public static int Loop(int n)
24      {
25          int s = 0;
26          for (int i = 0; i < n; i++) s += i;
27          return s;
28      }
29
30      public static async Task<int> TwiceAsync(int x)
31      {
32          await Task.Yield();
33          int y = x * 2;
34          return y;
35      }
36
37      public static int Guarded(int x)
38      {
39          try { return 10 / x; }
40          catch (DivideByZeroException) { return -1; }
41          finally { Counter++; }
42      }
43
44      public static int Counter;
45
46      public static int FromOtherFile(int x)
47      {
48  #line 100 "Generated.txt"
49          int y = x + 1;
50  #line default
51          return y;
52      }
53  }
```

The project sets `<Deterministic>true</Deterministic>` and
`<PathMap>$(MSBuildProjectDirectory)=/src/Lab.Cs</PathMap>`, so the paths in
the dumps are short and the bytes are reproducible. The F# twin of this
program appears in section 4.6.

The dumps were made with two small tools that you can rebuild in a few
minutes:

- `pdbdump`, about 200 lines of C# over `System.Reflection.Metadata` (SRM).
  It prints the debug directory, the PDB streams, every PDB table, each
  method's raw sequence point blob, the IL with the sequence points marked,
  and the local scopes.
- `decode_sp.py`, about 70 lines of Python that decode a sequence point blob
  from its hex bytes **without** SRM. Two independent decoders that agree are
  the cheapest way to trust either one.

Primary sources, with the exact revision read:

| Source | Path |
| --- | --- |
| Portable PDB spec | `dotnet/runtime@0b981f3d0cc7:docs/design/specs/PortablePdb-Metadata.md` |
| Debug directory spec | `dotnet/runtime@0b981f3d0cc7:docs/design/specs/PE-COFF.md` |
| SRM sequence point reader | `dotnet/runtime@0b981f3d0cc7:src/libraries/System.Reflection.Metadata/src/System/Reflection/Metadata/PortablePdb/SequencePointCollection.cs` |
| SRM PDB ID derivation | `dotnet/runtime@0b981f3d0cc7:src/libraries/System.Reflection.Metadata/src/System/Reflection/Metadata/BlobContentId.cs` |
| SRM PDB writer | `.../System/Reflection/Metadata/Ecma335/PortablePdbBuilder.cs` (same revision) |
| Roslyn PDB writer | `dotnet/roslyn@643def479a8d:src/Compilers/Core/Portable/PEWriter/MetadataWriter.PortablePdb.cs` |
| Roslyn CDI kinds | `dotnet/roslyn@643def479a8d:src/Dependencies/CodeAnalysis.Debugging/PortableCustomDebugInfoKinds.cs` |
| F# PDB writer | `dotnet/fsharp@a0dd70735129:src/Compiler/AbstractIL/ilwritepdb.fs` |

---

## 4.1 Two Files, One Identity

A Debug build produces a pair:

```text
bin/Debug/net9.0/
  Lab.Cs.dll    5,632 bytes   types, IL, metadata        (chapters 1-3)
  Lab.Cs.pdb   11,268 bytes   documents, lines, locals   (this chapter)
```

The pair must stay a pair. A debugger that loads the wrong PDB would put
breakpoints on the wrong lines. A coverage tool that pairs the wrong PDB
would report the wrong lines as covered, and nothing would warn you. So the
two files carry matching fingerprints.

### The DLL side: three debug directory entries

Chapter 1 showed the PE **debug directory**. Our DLL has three entries:

```text
DebugDirectory CodeView     stamp=0xDBFF5280 ver=256.0x504D size=64
DebugDirectory PdbChecksum  stamp=0x00000000 ver=1.0x0000   size=39
DebugDirectory Reproducible stamp=0x00000000 ver=0.0x0000   size=0
```

The CodeView entry's data, as raw bytes from the file:

```text
00000ea4: 52 53 44 53 66 62 51 83 66 2b 51 4b 8e 91 9e cb  RSDSfbQ.f+QK....
00000eb4: 49 26 b5 30 01 00 00 00 2f 73 72 63 2f 4c 61 62  I&.0..../src/Lab
00000ec4: 2e 43 73 2f 6f 62 6a 2f 44 65 62 75 67 2f 6e 65  .Cs/obj/Debug/ne
00000ed4: 74 39 2e 30 2f 4c 61 62 2e 43 73 2e 70 64 62 00  t9.0/Lab.Cs.pdb.
          ^^^^^^^^^^^ ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
          "RSDS"      16-byte GUID ...
                      ... ^^^^^^^^^^^ Age = 1, then a NUL-terminated path
```

Reading `PE-COFF.md`, section "CodeView Debug Directory Entry (type 2)":

| Field | Bytes here | Meaning |
| --- | --- | --- |
| Signature | `52 53 44 53` | ASCII `RSDS` |
| Guid | `66 62 ... b5 30` | first 16 bytes of the PDB ID |
| Age | `01 00 00 00` | always 1 for Portable PDB |
| Path | `/src/Lab.Cs/obj/...pdb\0` | a hint only; may not exist |
| (entry) Stamp | `0xDBFF5280` | last 4 bytes of the PDB ID |
| (entry) Minor | `0x504D` | ASCII `PM`: "this is a Portable PDB" |

The spec says: *"Together 16B of the Guid concatenated with 4B of the
TimeDateStamp field of the entry form a PDB ID that should be used to match
the PE/COFF image with the associated PDB."* The path is only a hint. Note the
PathMap at work: the build ran in a scratch directory, yet the path says
`/src/Lab.Cs`.

The PdbChecksum entry holds an algorithm name and a hash:

```text
00000ee4: 53 48 41 32 35 36 00 66 62 51 83 66 2b 51 3b 0e  SHA256.fbQ.f+Q;.
00000ef4: 91 9e cb 49 26 b5 30 80 52 ff db 9b ef 7e ea 24  ...I&.0.R....~.$
00000f04: 3d d0 23 ec 3d 0f d4                             =.#.=..
```

`SHA256\0` and then 32 bytes of SHA-256. The Reproducible entry (type 16) has
no data at all. Its presence is the claim "this file is deterministic".

### The PDB side: a metadata database

A Portable PDB is not a new format. It reuses the ECMA-335 metadata layout
from chapter 2: the same `BSJB` root, the same stream headers, the same
compressed integers, and the same table encoding. Only the tables differ.

```text
00000000: 4253 4a42 0100 0100 0000 0000 0c00 0000  BSJB............
00000010: 5044 4220 7631 2e30 0000 0000 0000 0600  PDB v1.0........
00000020: 7c00 0000 6000 0000 2350 6462 0000 0000  |...`...#Pdb....
00000030: dc00 0000 9401 0000 237e 0000 7002 0000  ........#~..p...
00000040: 1400 0000 2353 7472 696e 6773 0000 0000  ....#Strings....
00000050: 8402 0000 0400 0000 2355 5300 8802 0000  ........#US.....
00000060: 8000 0000 2347 5549 4400 0000 0803 0000  ....#GUID.......
00000070: fc28 0000 2342 6c6f 6200 0000 6662 5183  .(..#Blob...fbQ.
```

| Offset | Bytes | Meaning |
| --- | --- | --- |
| 0x00 | `42 53 4a 42` | `BSJB`, the metadata root signature |
| 0x04 | `01 00 01 00` | major 1, minor 1 |
| 0x0C | `0c 00 00 00` | version string length 12 (padded) |
| 0x10 | `PDB v1.0\0\0\0\0` | the version string: this is a PDB, not a DLL |
| 0x1E | `06 00` | 6 streams follow |
| 0x20 | `7c 00 00 00 60 00 00 00 #Pdb` | `#Pdb` at offset 0x7C, 96 bytes |
| ... | | `#~` 404, `#Strings` 20, `#US` 4, `#GUID` 128, `#Blob` 10,492 |

Six streams. Five of them have the same names as in a DLL, but they are
**separate heaps**. A `#Strings` index in the PDB points into the PDB's own
`#Strings`, never into the DLL's.

### The #Pdb stream: the glue

The sixth stream exists only in a standalone PDB. Its 96 bytes:

```text
66 62 51 83 66 2B 51 4B 8E 91 9E CB 49 26 B5 30   PDB ID: GUID part (16)
80 52 FF DB                                       PDB ID: stamp part (4)
00 00 00 00                                       EntryPoint: 0 (a library)
57 17 02 0A 09 0A 00 00                           ReferencedTypeSystemTables
01 00 00 00  1C 00 00 00  03 00 00 00  06 00 00 00  row counts ...
0A 00 00 00  0A 00 00 00  01 00 00 00  1E 00 00 00
13 00 00 00  07 00 00 00  02 00 00 00  01 00 00 00
01 00 00 00  01 00 00 00  01 00 00 00  02 00 00 00
```

The layout comes from the spec's "#Pdb stream" table:

| Offset | Size | Field | Here |
| --- | --- | --- | --- |
| 0 | 20 | PDB id | matches the CodeView GUID + stamp exactly |
| 20 | 4 | EntryPoint | 0: a class library has no `Main` |
| 24 | 8 | ReferencedTypeSystemTables | a 64-bit mask, one bit per DLL table |
| 32 | 4*n | TypeSystemTableRows | one row count per set bit |

The mask `0x00000A090A021757` has 16 bits set: tables 0x00 Module, 0x01
TypeRef, 0x02 TypeDef, 0x04 Field, 0x06 MethodDef, 0x08 Param, 0x09
InterfaceImpl, 0x0A MemberRef, 0x0C CustomAttribute, 0x11 StandAloneSig, 0x19
MethodImpl, 0x1B TypeSpec, 0x20 Assembly, 0x23 AssemblyRef, 0x29 NestedClass,
and 0x2B MethodSpec. The 16 counts that follow (1, 28, 3, 6, 10, 10, 1, 30,
19, 7, 2, 1, 1, 1, 1, 2) are exactly the DLL's row counts. We checked them
against the DLL's own `#~` stream with the repository's Python
`clr-pe-file` table-layout parser.

Why copy the DLL's row counts into the PDB? Because PDB tables point *into*
DLL tables. For example, `MethodDebugInformation` has one row per
`MethodDef`, and `LocalScope.Method` is a MethodDef row number. ECMA-335
makes an index 2 bytes wide if the target table has fewer than 2^16 rows
and 4 bytes otherwise. A PDB reader must know the DLL's row counts to know
how wide its own columns are. Copying them in lets you read the PDB without
opening the DLL.

> **What goes wrong if...** your instrumenter adds a type, a field and two
> methods (it will: the probe class), but copies the old `#Pdb` stream?
> Every row count in the mask is now stale. If MethodDef grows from 65,535 to
> 65,536 rows, every MethodDef index in the PDB changes width from 2 to 4
> bytes. A reader would then misread every column after it. The rewritten
> PDB must take its counts from the rewritten DLL.

### How the PDB ID is computed

For a deterministic build the PDB ID is a hash, not a random GUID. The
`pdbdump` tool checks this directly:

```text
SHA256(pdb with ID zeroed) == PdbChecksum: True
BlobContentId.FromHash(SHA256) == PDB ID: True

SHA256, first 20 bytes:
  66 62 51 83 66 2B 51 3B 0E 91 9E CB 49 26 B5 30 80 52 FF DB
PDB ID:
  66 62 51 83 66 2B 51 4B 8E 91 9E CB 49 26 B5 30 80 52 FF DB
                       ^^ ^^                               ^^
  byte 7: version 4    byte 8: variant 10b    byte 19: stamp top bit
  (3B -> 4B)           (0E -> 8E)             (DB already has it)
```

The recipe:

1. Write the whole PDB with the 20 ID bytes set to zero.
2. Hash it with SHA-256. That hash goes into the DLL's **PdbChecksum** entry
   unchanged.
3. Feed the hash to `BlobContentId.FromHash`. That function (lines 98-117 of
   `BlobContentId.cs`) takes bytes 0-15 as a GUID but forces the RFC 4122
   version nibble to 4 and the variant bits to `10`. Here `3B` became `4B`
   and `0E` became `8E`. It takes bytes 16-19 as the stamp and forces the
   top bit on: `0x80000000 | ...`.
4. Write that GUID and stamp into the PDB's `#Pdb` stream and into the DLL's
   CodeView entry.

The `PE-COFF.md` "Portable PDB Checksum" section explains the zeroing:
*"Excluding the PDB ID allows the compiler to calculate a single hash of the
PDB file content and use it to generate both deterministic PDB ID and PDB
checksum."* F# does the same: `ilwritepdb.fs` lines 883-889 hash the content
and call `BlobContentId.FromHash`.

Building the project twice gives the same ID (`66 62 51 83 ...`) both times.
This is what "deterministic" buys a coverage tool: the same source gives the
same PDB, so a cached report can be keyed by PDB ID.

### Three different identities

Do not confuse these three:

| Identity | Where | Derived from | Changes when |
| --- | --- | --- | --- |
| MVID | DLL `Module` table, `#GUID` | hash of the DLL (deterministic builds) | the module content changes |
| PDB ID | `#Pdb` stream + CodeView entry | hash of the PDB with the ID zeroed | the PDB content changes |
| COFF TimeDateStamp | DLL COFF header | hash of the DLL (deterministic builds) | the DLL changes |

In our DLL: MVID `fefbee82-7435-4465-aa39-7dd79814ed36`, PDB ID GUID
`83516266-2b66-4b51-8e91-9ecb4926b530`, COFF stamp `0xE7CFA947`. All three
look random. All three are hashes.

---

## 4.2 The Debug Tables

The PDB's `#~` stream holds eight tables. The spec numbers them 0x30-0x37 so
that they can never collide with the DLL's tables (0x00-0x2C):

```text
table 0x30 Document                 rows=   5 rowSize=8
table 0x31 MethodDebugInformation   rows=  10 rowSize=4
table 0x32 LocalScope               rows=   9 rowSize=16
table 0x33 LocalVariable            rows=   6 rowSize=6
table 0x34 LocalConstant            rows=   0 rowSize=4
table 0x35 ImportScope              rows=   3 rowSize=4
table 0x36 StateMachineMethod       rows=   1 rowSize=4
table 0x37 CustomDebugInformation   rows=  12 rowSize=6
```

How they relate:

```text
             DLL                                PDB
   +----------------------+        +-------------------------------+
   | MethodDef row 1..10  |<-------| MethodDebugInformation 1..10  |
   |   (Abs, Sum3, ...)   |  1:1   |   Document, SequencePoints -->+--> #Blob
   +----------------------+        +-------------------------------+
              ^                     | LocalScope (Method, ImportScope,
              |---------------------|   VariableList, StartOffset, Length)
              |                     |    `-> LocalVariable (Index, Name)
              |                     | ImportScope (Parent, Imports blob)
              |                     | StateMachineMethod (MoveNext, Kickoff)
              `---------------------| CustomDebugInformation
                                    |   (Parent, Kind, Value)
                                    | Document
                                    |   (Name, HashAlgorithm, Hash, Language)
                                    +-------------------------------+
```

### Document (0x30)

```text
doc#1 name=/src/Lab.Cs/Calc.cs
   nameBlob=2F 00 01 05 0C
   hashAlg=8829d00f-11b8-4213-878b-770e8597ac16
   hash=2EA6DAE79F8811F04918417B34FCB13C03E7585984E9A62AC89FD7B9C45E06F3
   lang=3f5162f8-07c6-11d3-9053-00c04fa302a1
doc#2 name=/src/Lab.Cs/obj/Debug/net9.0/Lab.Cs.GlobalUsings.g.cs
doc#3 name=/src/Lab.Cs/obj/Debug/net9.0/
           .NETCoreApp,Version=v9.0.AssemblyAttributes.cs
doc#4 name=/src/Lab.Cs/obj/Debug/net9.0/Lab.Cs.AssemblyInfo.cs
doc#5 name=/src/Lab.Cs/Generated.txt
   hashAlg=nil hash=nil
```

Four details matter for a coverage tool:

- **The name is compressed.** `2F 00 01 05 0C` decodes as: separator `/`
  (0x2F), then four compressed `#Blob` offsets, one per path part. Offset 0
  is the empty string, so the name starts with `/`. Offsets 1, 5 and 12 hold
  `src`, `Lab.Cs` and `Calc.cs`. Every path in this PDB reuses the `src` and
  `Lab.Cs` parts.
- **The hash is of the source file's bytes.** GUID `8829d00f-...` means
  SHA-256. A report generator can compare this hash against the file on disk
  and refuse to annotate a source file that has changed since the build.
- **`#line` documents have no hash.** `Generated.txt` exists only because of
  the `#line 100 "Generated.txt"` directive. The compiler never read such a
  file, so it has nothing to hash.
- **Documents without code are still listed.** Documents 2-4 are generated
  attribute files. They have no sequence points in this build.

### MethodDebugInformation (0x31)

There is one row per DLL `MethodDef`, in the same order. Row *k* describes
method token `0x06000000 | k`. Each row has two columns: `Document` (the
single document of the method, or 0 if its points span several) and
`SequencePoints` (a `#Blob` index). Section 4.3 decodes that blob.

### LocalScope (0x32) and LocalVariable (0x33)

```text
## Calc::Loop
  LocalScope [IL_0000, IL_001D) importScope#3 vars: s=slot0
  LocalScope [IL_0003, IL_0017) importScope#3 vars: i=slot1
```

A scope is an IL range in which some local variable *slots* have names.
`i` exists only inside the `for` statement, so its scope is the narrower
range `[IL_0003, IL_0017)`. Note what is **not** here: slots 2 and 3 (the
`bool` that holds `i < n`, and the return-value temporary) have no names.
Unnamed slots are compiler temporaries.

The spec's rules for this table become rules for a rewriter (section 4.8):

- sorted by Method, then StartOffset ascending, then Length descending;
- *"The first scope of each Method shall span all IL instructions of the
  Method, i.e. StartOffset shall be 0 and Length shall be equal to the size
  of the IL stream"*;
- every StartOffset and end must fall on an instruction boundary;
- two scopes of one method either nest or do not overlap.

### ImportScope (0x35)

`using` directives, so that a debugger can evaluate `Task.Yield()` in the
watch window without the namespace prefix. Coverage ignores this table, but a
rewriter must copy it through and keep `LocalScope.ImportScope` pointing at
the right rows.

### StateMachineMethod (0x36)

```text
MoveNext <TwiceAsync>d__4::MoveNext  <- kickoff Calc::TwiceAsync
```

The compiler turns `async` methods into a hidden class with a `MoveNext`
method. Most of the user's code (lines 32-34) now lives in `MoveNext`, not in
`TwiceAsync`. This table maps one back to the other. A coverage report that
wants to say "`TwiceAsync` is 100% covered" needs this row. Without it the
report would list a method called `MoveNext` in a class called
`<TwiceAsync>d__4`.

### CustomDebugInformation (0x37)

A catch-all, keyed by a GUID **Kind**. Our C# Debug build has these:

```text
cdi parent=Calc::Abs        kind=EncLocalSlotMap                [4]
cdi parent=ModuleDefinition kind=CompilationOptions             [602]
cdi parent=ModuleDefinition kind=CompilationMetadataReferences  [9119]
cdi parent=Calc::TwiceAsync kind=EncStateMachineStateMap        [4]
cdi parent=<TwiceAsync>d__4::MoveNext kind=AsyncMethodSteppingInformation [13]
     00 00 00 00 2F 00 00 00 4B 00 00 00 09
cdi parent=<TwiceAsync>d__4::MoveNext kind=StateMachineHoistedLocalScopes [8]
     00 00 00 00 B6 00 00 00
(and more EncLocalSlotMap rows)
```

The names come from Roslyn's `PortableCustomDebugInfoKinds.cs`. Two kinds are
not described in `PortablePdb-Metadata.md` at all: `EncStateMachineStateMap`
(`8B78CD68-...`) and `AsyncMethodSteppingInformation` (`54FD2AC5-...`). To
learn their layout we read the writer. Roslyn's
`SerializeAsyncMethodSteppingInfo` (`MetadataWriter.PortablePdb.cs` lines
578-597) writes:

```text
uint32  CatchHandlerOffset + 1         00 00 00 00  -> -1: none reported
repeat:
  uint32  YieldOffset                  2F 00 00 00  -> IL_002F
  uint32  ResumeOffset                 4B 00 00 00  -> IL_004B
  compressed  MoveNext MethodDef row   09           -> row 9
```

These are **IL offsets stored in a blob**. A rewriter that only fixes the
sequence points and scopes misses them. The same is true of
`StateMachineHoistedLocalScopes`: pairs of `uint32 start, uint32 length`,
here `[0, 0xB6)`. Both values change when you insert probes into `MoveNext`.

> **Lesson.** The PDB has IL offsets in at least four places: sequence point
> blobs, `LocalScope` rows, `StateMachineHoistedLocalScopes` blobs, and
> `AsyncMethodSteppingInformation` blobs. Only the first two are visible as
> table columns. Section 4.8 lists them all.

The two module-level CDIs dominate the file size.
`CompilationMetadataReferences` (9,119 bytes) lists every reference
assembly that the compiler saw. `CompilationOptions` (602 bytes) records the
compiler version and flags. Together they are 86% of this PDB. They exist so
that a tool can rebuild the DLL exactly. Coverage ignores them, but a
rewriter must not drop them by accident.

---

## 4.3 Decoding A Sequence Point Blob By Hand

A **sequence point** says "the IL starting at offset X implements the source
text from (line, column) to (line, column) in document D". The spec defines a
sequence point as a quintuple plus a document: IL offset, start line, start
column, end line, end column, document.

### The integer encodings

The blob uses two encodings from ECMA-335 II.23.2:

```text
unsigned compressed:
  0xxxxxxx                              1 byte,  0 .. 0x7F
  10xxxxxx xxxxxxxx                     2 bytes, 0 .. 0x3FFF
  110xxxxx xxxxxxxx xxxxxxxx xxxxxxxx   4 bytes, 0 .. 0x1FFFFFFF

signed compressed: take the 1, 2 or 4 byte unsigned value u.
  value = u >> 1, and if (u & 1) subtract 0x40, 0x2000 or 0x10000000
  (the sign lives in the lowest bit, so small negatives stay 1 byte)
```

A few signed examples from the blobs below:

| Byte | u | u & 1 | value |
| --- | --- | --- | --- |
| `02` | 2 | 0 | +1 |
| `16` | 22 | 0 | +11 |
| `6B` | 107 | 1 | 53 - 64 = -11 |
| `79` | 121 | 1 | 60 - 64 = -4 |
| `1F` | 31 | 1 | 15 - 64 = -49 |

### The record grammar

From the spec:

```text
Blob ::= header SequencePointRecord (SequencePointRecord | document-record)*

header:          LocalSignature (StandAloneSig row id)
                 InitialDocument   -- only if MethodDebugInformation.Document
                                      is 0

sequence-point-record:
  dILOffset      first: ILOffset; later: ILOffset - previous.ILOffset (non-zero)
  dLines         EndLine - StartLine                              (unsigned)
  dColumns       EndColumn - StartColumn   unsigned non-zero if dLines = 0,
                                           signed otherwise
  dStartLine     first visible: absolute; later: signed delta from the
                 previous VISIBLE point
  dStartColumn   same

hidden-sequence-point-record:
  dILOffset, then dLines = 0, dColumns = 0       (nothing else)

document-record:
  dILOffset = 0, then Document row id
```

Three tricks keep the blob small:

1. Every value is a **delta** from the previous one, so most fit in a byte.
2. A point whose `dLines` and `dColumns` are both 0 is **hidden**. That
   costs 3 bytes instead of 5 or more. (A visible point on one line cannot
   have `dColumns = 0`, because the spec requires End Column > Start Column.)
3. A `dILOffset` of 0 is impossible for a real point (offsets strictly
   increase), so 0 is free to mean "a document change follows".

### Example 1: `Sum3`, a multi-line statement and two statements on one line

`MethodDebugInformation` row 2 says `Document = 1`. Its blob has 31 bytes:

```text
02 00 00 01 0D 05 01 02 10 02 08 06 00 0A 06 00 02 00 0A 00 16 02 00 19 02 6B
0A 00 01 02 79
```

Decoded byte by byte by `decode_sp.py`:

```text
  02           header LocalSignature = StandAloneSig row 2
  00           dILOffset = 0    -> IL_0000
  00             dLines (End-Start) = 0
  01             dColumns (End-Start) = 1
  0D             StartLine = 13 (absolute, first visible point)
  05             StartColumn = 5 (absolute)
               => IL_0000 (13,5)-(13,6)          the "{" on line 13
  01           dILOffset = 1    -> IL_0001
  02             dLines (End-Start) = 2
  10             dColumns (End-Start) = 8       signed, because dLines > 0
  02             dStartLine = +1 (signed) -> 14
  08             dStartColumn = +4 (signed) -> 9
               => IL_0001 (14,9)-(16,17)         ONE point, THREE lines
  06           dILOffset = 6    -> IL_0007
  00             dLines (End-Start) = 0
  0A             dColumns (End-Start) = 10
  06             dStartLine = +3 (signed) -> 17
  00             dStartColumn = +0 (signed) -> 9
               => IL_0007 (17,9)-(17,19)         "int d = 1;"
  02           dILOffset = 2    -> IL_0009
  00             dLines (End-Start) = 0
  0A             dColumns (End-Start) = 10
  00             dStartLine = +0 (signed) -> 17
  16             dStartColumn = +11 (signed) -> 20
               => IL_0009 (17,20)-(17,30)        "int e = 2;"  same line
  02           dILOffset = 2    -> IL_000B
  00             dLines (End-Start) = 0
  19             dColumns (End-Start) = 25
  02             dStartLine = +1 (signed) -> 18
  6B             dStartColumn = -11 (signed) -> 9
               => IL_000B (18,9)-(18,34)         the return
  0A           dILOffset = 10   -> IL_0015
  00             dLines (End-Start) = 0
  01             dColumns (End-Start) = 1
  02             dStartLine = +1 (signed) -> 19
  79             dStartColumn = -4 (signed) -> 5
               => IL_0015 (19,5)-(19,6)          the "}" on line 19
```

SRM's decoder prints the same six points. Next to the IL:

```text
    IL_0000: nop              <-- SP line 13   "{"
    IL_0001: ldarg.0          <-- SP line 14   lines 14..16
    IL_0002: ldarg.1
    IL_0003: add
    IL_0004: ldarg.2
    IL_0005: add
    IL_0006: stloc.0
    IL_0007: ldc.i4.1         <-- SP line 17   int d = 1;
    IL_0008: stloc.1
    IL_0009: ldc.i4.2         <-- SP line 17   int e = 2;
    IL_000A: stloc.2
    IL_000B: ldloc.0          <-- SP line 18
    ...
    IL_0013: br.s IL_0015
    IL_0015: ldloc.3          <-- SP line 19   "}"
    IL_0016: ret
```

A sequence point covers the IL **from its offset up to the next point's
offset**. So "line 17, first statement" is the two instructions at
`IL_0007`-`IL_0008`.

### Example 2: `Abs`, a hidden point

```text
blob: 01 00 00 01 06 05 01 00 0A 02 08 05 00 00 03 00 0A 02 08 05 00 09 02 79
      04 00 01 02 79
...
  05           dILOffset = 5    -> IL_0006
  00             dLines = 0
  00             dColumns = 0  => HIDDEN point (line 0xFEEFEE)
  03           dILOffset = 3    -> IL_0009
  00             dLines = 0
  0A             dColumns = 10
  02             dStartLine = +1 -> 8      (delta from line 7, the last VISIBLE
  08             dStartColumn = +4 -> 13    point: the hidden one is skipped)
```

```text
    IL_0000: nop             <-- SP line 6  "{"
    IL_0001: ldarg.0         <-- SP line 7  if (x < 0)
    IL_0002: ldc.i4.0
    IL_0003: clt
    IL_0005: stloc.0
    IL_0006: ldloc.0         <-- hidden SP
    IL_0007: brfalse.s IL_000E
    IL_0009: ldarg.0         <-- SP line 8  return -x;
```

The **hidden** sequence point (`0xFEEFEE` is its magic line number, from
`SequencePoint.cs` line 13 `HiddenLine = 0xfeefee`) says: "the IL from here
to the next point belongs to no line". The compiler marks `IL_0006` hidden
because the branch on the saved condition is glue, not the user's `if`. A
debugger never stops on a hidden point. A coverage tool must never count one
as a line.

### Example 3: `FromOtherFile`, two documents in one method

Because of `#line 100 "Generated.txt"`, the method's points span two
documents. Its `MethodDebugInformation.Document` is therefore **0**, and the
blob begins with an `InitialDocument`:

```text
  06           header LocalSignature = StandAloneSig row 6
  01           header InitialDocument = doc#1  (MDI.Document is nil)
  00           dILOffset = 0    -> IL_0000
  00 01 2F 05    => IL_0000 (47,5)-(47,6) doc#1
  00           document-record marker (dIL=0)
  05             Document = doc#5
  01           dILOffset = 1    -> IL_0001
  00 0E 6A 08    => IL_0001 (100,9)-(100,23) doc#5   dStartLine = +53
  00           document-record marker (dIL=0)
  01             Document = doc#1
  04           dILOffset = 4    -> IL_0005
  00 09 1F 00    => IL_0005 (51,9)-(51,18) doc#1     dStartLine = -49
  04 00 01 02 79 => IL_0009 (52,5)-(52,6) doc#1
```

Two traps hide here:

- The first point has `dILOffset = 0`, which is legal **only** because it is
  first. Every later 0 is a document record. A decoder that does not track
  "first" misreads the blob.
- The line deltas **cross documents**: `+53` jumps from line 47 of `Calc.cs`
  to line 100 of `Generated.txt`. A line number means nothing without its
  document.

This is not exotic. Razor views, source generators, and `#line` in generated
parsers all produce multi-document methods.

> **What goes wrong if...** a coverage tool keys hits by `(method, line)`
> instead of `(document, line)`? Line 100 of `Generated.txt` is reported as
> line 100 of `Calc.cs`. `Calc.cs` has only 53 lines, so the report either
> crashes or invents a line.

---

## 4.4 Source Mapping: Hashes, SourceLink, Embedded PDBs

### Document hashes

Every real document row carries a SHA-256 of the source bytes the compiler
read. A report generator can now say "I am annotating exactly the file that
was compiled". If the hash does not match the file on disk, the right answer
is to refuse, not to guess.

### SourceLink

In CI the build path (`/home/runner/work/...`) does not exist on a
developer's machine. Path mapping (`PathMap`, or `ContinuousIntegrationBuild`,
which maps to `/_/`) makes the paths deterministic. **SourceLink** then says
where to download them. We built a copy of the library inside a git
repository with a GitHub `origin`. The SDK's built-in SourceLink support
added a module-level CDI of kind `CC110556-...`:

```text
cdi parent=ModuleDefinition kind=SourceLink value[117]=
{"documents":{"/_/*":
  "https://raw.githubusercontent.com/example-org/lab/<commit>/*"}}
```

Document names in that build became `/_/Lab.Emb/Calc.cs`. A consumer maps
`/_/` to the URL with the commit hash.

### What coverlet does when sources are missing

This interacts with coverage in a way we hit by accident. Our first test run
used the PathMap build, so the PDB's documents said `/src/Lab.Cs/Calc.cs`,
which does not exist on disk. `coverlet.msbuild` 6.0.2 printed a table with
**no rows** and failed the 80% gate at 0%. Only at `-v:d` does it say why:

```text
[coverlet] Excluding module from instrumentation: .../Lab.Cs.dll,
           pdb without any local source files
```

Coverlet's `ExcludeAssembliesWithoutSources` heuristic
(`Instrumenter.CanInstrument`, `Instrumenter.cs` lines 102-120 at v6.0.2;
the message comes from `InstrumentationHelper.cs` line 191) silently skips a module whose PDB documents are not
on disk. The symptom is exactly the same as the exit race in chapter 6. Two
unrelated causes give one symptom, "0%", and neither leaves a trace at
default verbosity. Chapter 6 turns this into a design rule: *no data* must be
a distinct failure, never a number.

### Embedded PDBs

With `<DebugType>embedded</DebugType>` there is no `.pdb` file. A fourth
debug directory entry appears:

```text
DebugDirectory CodeView            stamp=0xCAB50F04 ver=256.0x504D size=36
                                   path=Lab.Emb.pdb
DebugDirectory PdbChecksum         ...
DebugDirectory Reproducible        ...
DebugDirectory EmbeddedPortablePdb stamp=0x00000000 ver=256.0x0100 size=6512
Embedded entry first 12 bytes: 4D 50 44 42 80 2B 00 00 95 9A 09 3C
                               M  P  D  B  uncompressed size = 0x2B80 = 11,136
                                           then raw Deflate data
```

After inflating it, the 11,136 bytes are an ordinary Portable PDB: `BSJB`,
`PDB v1.0`, a `#Pdb` stream, and a PDB ID that matches the CodeView entry.
The CodeView entry is still present (with just a file name) so that older
tools can find an extracted copy.

| | Standalone | Embedded |
| --- | --- | --- |
| Files | `.dll` + `.pdb` | `.dll` only |
| Pairing | PDB ID in CodeView = PDB ID in `#Pdb` | same, both inside one file |
| Rewriter must | write a new `.pdb`, update CodeView + PdbChecksum | re-deflate, rewrite entry type 17 and its size, update CodeView + PdbChecksum |
| Typical use | Debug builds, symbol servers | NuGet packages, single-file apps |

A coverage instrumenter has to read both. The simplest robust plan is to
read either form into one in-memory model, then write the **same form** that
came in.

---

## 4.5 What "A Line" Means For Line Coverage

Now the central question. "Line 17 is covered" can mean several things. The
PDB gives us sequence points, not lines, so a coverage tool must choose a
rule. Coverlet's rule (from `Instrumenter.AddInstrumentationCode`,
`Instrumenter.cs` lines 641-659 at v6.0.2) is:

1. put one probe before the first instruction of every **visible** sequence
   point;
2. register **every line from StartLine to EndLine** of that point as a
   coverable line;
3. a line is covered if **any** probe registered on it fired; its hit count
   is the **sum** of those probes.

Here is what that rule produced for our tests (`coverage.cobertura.xml`
from `coverlet.collector` 6.0.2; the tests call `Abs(-3)`, `Sum3(1,2,3)`,
`Sign(5)`, `Loop(4)`, `TwiceAsync(4)`, `Guarded(2)` and `FromOtherFile(1)`):

| Line | Source | Points on line | Reported |
| --- | --- | --- | --- |
| 7 | `if (x < 0)` | 1 visible + 1 hidden | hits=1, branch 50% (1/2) |
| 9 | `return x;` | 1 | **hits=0** |
| 14 | `int total = a` | 1 point spans 14-16 | hits=1 |
| 15 | `+ b` | (same point) | hits=1 |
| 16 | `+ c;` | (same point) | hits=1 |
| 17 | `int d = 1; int e = 2;` | 2 | hits=2 |
| 21 | the nested `?:` | 1 for the whole expression | hits=1, branch 25% (1/4) |
| 26 | the `for` line | 4 visible + 2 hidden | hits=14, branch 100% |
| 40 | `catch (...) { return -1; }` | 3 | **hits=0** |
| 41 | `finally { Counter++; }` | 3 | hits=3 |

Total: 30 of 32 lines covered, which is the 93.75% in the coverage table.

Read the consequences carefully. They are not obvious:

- **One statement can be three "lines".** Lines 15 and 16 contain only
  `+ b` and `+ c;`. They count as covered lines because the point spans them.
  A long multi-line call inflates both the numerator and the denominator.
- **Two statements share one "line".** Line 17 counts once. If only the first
  statement ran (because the second threw), line 17 would still be covered.
- **A `?:` chain is one line and one point.** Line 21 is 100% line-covered
  although only one of three results was ever produced. Only **branch**
  coverage shows the gap.
- **Hidden points never become lines.** The `for` loop's hidden points (the
  initial jump to the condition and the backward branch) add no line.
- **Braces are lines in Debug builds.** Lines 6, 10, 13 and 19 are `{` and
  `}`. They are coverable only because the Debug compiler emits a `nop` with
  a point for each.

### Debug and Release disagree about the denominator

Build the same file in **Release**, and `Abs` loses its brace points:

```text
Debug   Abs: IL_0000 (6,5)  IL_0001 (7,9)  IL_0006 hidden  IL_0009 (8,13)
             IL_000E (9,9)  IL_0012 (10,5)                 5 lines: 6,7,8,9,10
Release Abs: IL_0000 (7,9)  IL_0004 (8,13)  IL_0007 (9,9)  3 lines: 7,8,9
```

The same test suite therefore gets a different percentage in Debug and
Release. A coverage gate must pin the build configuration, or the threshold
is meaningless. The repository's BUILD files run `dotnet test` with its
default Debug configuration. Keep it that way, and record the configuration
in the report.

### Branch coverage lives in the IL, not in the PDB

The PDB has no notion of a branch. Branch coverage comes from the IL's
conditional branches (`brtrue`, `brfalse`, `beq`, `bgt.s`, `switch`, ...),
each attributed to the line of the sequence point that contains it:

```text
## Calc::Sign   one sequence point: (21,41)-(21,79)
    IL_0000: ldarg.0  <-- SP line 21
    IL_0001: ldc.i4.0
    IL_0002: bgt.s IL_0016        branch 1: taken / not taken
    IL_0004: ldarg.0
    IL_0005: ldc.i4.0
    IL_0006: blt.s IL_000F        branch 2: taken / not taken
    IL_0008: ldstr "zero"
    ...
```

Two conditional branches give four outcomes, hence "25% (1/4)" when only
`Sign(5)` ran. The hard part is that compilers emit many branches that the
user never wrote: the `IsCompleted` check after every `await`, lambda cache
checks, `using` disposal, iterator state dispatch, exception filters. Coverlet's
`CecilSymbolHelper.GetBranchPoints` (`CecilSymbolHelper.cs` line 975 onwards,
1,526 lines in total) is a long list of pattern matchers such as
`SkipMoveNextPrologueBranches`, `SkipIsCompleteAwaiters`,
`SkipLambdaCachedField` and `SkipGeneratedBranchesForAwaitForeach`. Each
matcher recognises one compiler idiom so that its branches are not counted.
These matchers are tied to particular compiler versions. Branch coverage
built this way is inherently heuristic, and it breaks silently when a compiler
changes its output.

Chapter 5 goes through these compiler idioms one feature at a time, for both
C# and F#, and says which generated branches to exclude and why.

> **Recommendation for our tool.** Start with sequence-point line coverage,
> with a precisely documented rule (this section). Add branch coverage later,
> as a separate metric with its own corpus of compiler-output fixtures. Never
> let a heuristic branch count gate a build until those fixtures exist.

---

## 4.6 C# And F# Emit Different Lines For The Same Program

The F# twin of `Calc.cs`:

```text
 6  let abs (x: int) =
 7      if x < 0 then
 8          -x
 9      else
10          x
11
12  let sum3 a b c =
13      let total = a
14                  + b
15                  + c
16      let d = 1 in let e = 2 in total + d + e - 3
17
18  let sign x = if x > 0 then "pos" elif x < 0 then "neg" else "zero"
19
20  let loop n =
21      let mutable s = 0
22      for i in 0 .. n - 1 do s <- s + i
23      s
24
25  let twiceAsync (x: int) =
26      task {
27          do! Task.Yield()
28          let y = x * 2
29          return y
30      }
...
34  let guarded x =
35      try
36          try 10 / x
37          with :? DivideByZeroException -> -1
38      finally
39          counter <- counter + 1
40
41  let pipeline xs = xs |> List.map (fun x -> x * 2) |> ...
        ... List.filter (fun x -> x > 2) |> List.sum   (one line in the file)
```

Side by side (both Debug builds):

| Construct | C# sequence points | F# sequence points |
| --- | --- | --- |
| `if` | `(7,9)-(7,19)` on the condition, hidden on the branch, then one per arm, plus `{` `}` | `(7,5)-(7,18)` (the whole `if x < 0 then`) on a `nop`, hidden on the compare, one per arm, no braces |
| multi-line expression | one point `(14,9)-(16,17)` | one point `(13,5)-(15,20)`, including `let total =` |
| several on one line | 2 points on line 17 | 3 points on line 16 (`let d`, `let e`, the sum) |
| conditional on one line | **1** point for the whole `?:` | **5** visible points + 2 hidden: one per test and per arm, all on line 18 |
| `for` loop | init, body, increment, condition on line 26 + 2 hidden | `for` keyword, body, and `i` on line 22 |
| `try/with` | `catch` clause | a **filter** clause (`EH Filter`) and 8 hidden points for the type test |
| `async`/`task` | a `StateMachineMethod` row, async stepping CDI, hoisted-scope CDI | **no** `StateMachineMethod` row, **no** CDI; the `MoveNext` has 35 hidden and 3 visible points |
| lambdas | (none in this sample) | closure classes named `Pipe #1 stage #1 at line 41@41`; locals named `Pipe #1 input at line 41` |
| CDIs in Debug | EnC slot maps, compilation options and references | none at all |
| sequence point header | LocalSignature **row id** (`02`) | LocalSignature **full token** (`D1 00 00 02` = `0x11000002`) |

Some consequences for a coverage tool:

- **F#'s one-line `if/elif/else` is better for line coverage than C#'s
  `?:`.** F# gives every arm its own point, so "line 18" is covered as soon
  as any part runs. A tool that wants to report "partially covered lines"
  can see from F#'s points which part ran. From C#'s single point it cannot.
- **F# async code is invisible to `StateMachineMethod`.** A tool that maps
  `MoveNext` back to its kickoff method through that table finds nothing for
  F# `task { }`. It must fall back to naming conventions (`twiceAsync@26`) or
  report the state machine class itself.
- **F# breaks the letter of the spec.** The header of every F# sequence point
  blob holds the full StandAloneSig *token* rather than the row id. We
  decoded `D1 00 00 02`: a 4-byte compressed integer, value `0x11000002`. The
  writer does this on purpose: `ilwritepdb.fs` line 719,
  `builder.WriteCompressedInteger(minfo.LocalSignatureToken)`. SRM does not
  care: `SequencePointCollection.cs` line 67 reads the value and throws it
  away. A strict reader that checks "LocalSignature <= StandAloneSig row
  count" rejects every F# PDB.

> **What goes wrong if...** your reader is stricter than the ecosystem? It
> rejects real compiler output. Validate what you **use**, and treat fields
> you ignore leniently but deliberately. Write the decision down, as in "we
> ignore the LocalSignature header because F# writes a token there", with a
> fixture that proves it.

---

## 4.7 Reading Code: The Decoder Loop In SRM

`SequencePointCollection.Enumerator.MoveNext` is short enough to read in
full. Its structure, condensed from lines 53-190:

```text
if first record:
    read LocalSignature (and discard it)
    if no single document: read InitialDocument
    offset = read unsigned
else:
    while (delta = read unsigned) == 0:      # document records
        document = read unsigned (row id, validated)
    offset += delta

read dLines, then dColumns (unsigned if dLines == 0, signed otherwise)
if dLines == 0 and dColumns == 0:
    hidden point (line 0xFEEFEE)
else if first visible point:
    startLine = read unsigned; startColumn = read unsigned
else:
    startLine += read signed; startColumn += read signed
validate ranges: line < 0x20000000, != 0xFEEFEE; column < 0x10000
```

Our Python `decode_sp.py` is this loop in about 50 lines. It agrees with SRM
on all 18 methods that have sequence points in the C# and F# DLLs, and on
the 7 methods of the rewritten DLL from section 4.8. That cross-check is worth keeping: the
repository's `clr-pe-file` package will need this decoder (section 7.9),
and an SRM-backed oracle is the natural differential test for it.

---

## 4.8 After Rewriting: What In The PDB Must Change

Suppose an instrumenter inserts a probe (`ldc.i4 <id>; call Hit`, 6 to 10
bytes depending on how the id is encoded) before each visible sequence point. Every IL offset after the first insertion
moves. Here is the complete list of what goes stale, found by diffing a real
PDB before and after a rewrite (chapter 7 builds that rewriter):

| Item | Where | Holds IL offsets? | Must change |
| --- | --- | --- | --- |
| Sequence point blobs | `MethodDebugInformation.SequencePoints` | yes, delta-encoded | re-encode every blob of every changed method |
| Local scopes | `LocalScope.StartOffset/Length` | yes | shift; the first scope must still start at 0 and cover the whole new body |
| Hoisted local scopes | CDI `6DA9A61E-...` on `MoveNext` | yes, `uint32` pairs | shift |
| Async stepping info | CDI `54FD2AC5-...` on `MoveNext` | yes: catch handler, yield, resume | shift |
| EnC maps | CDI `755F52A8-...`, `A643004C-...` | syntax offsets, not IL | keep, unless locals are added |
| New methods | `MethodDebugInformation` | | one new row per added MethodDef (empty blob is fine) |
| Row counts | `#Pdb` TypeSystemTableRows + mask | | copy from the **new** DLL |
| PDB ID | `#Pdb` stream | | recompute from the new PDB content |
| CodeView entry | DLL debug directory | | new GUID + stamp; path to the new file |
| PdbChecksum | DLL debug directory | | SHA-256 of the new PDB with its ID zeroed |
| Embedded PDB | DLL debug directory type 17 | | re-deflate the new PDB, rewrite its size |

Here is the before and after for `Abs`, written by a minimal Mono.Cecil-based
rewriter:

```text
BEFORE                                   AFTER
IL_0000 (6,5)                            IL_0006 (6,5)
IL_0001 (7,9)                            IL_000D (7,9)
IL_0006 hidden                           IL_0012 hidden
IL_0009 (8,13)                           IL_001B (8,13)
IL_000E (9,9)                            IL_0026 (9,9)
IL_0012 (10,5)                           IL_0030 (10,5)
codeSize=20                              codeSize=50
LocalScope [IL_0000, IL_0014)            LocalScope [IL_0006, IL_0032)   <-- BUG
```

and for the async method's CDIs:

```text
AsyncMethodSteppingInformation  BEFORE 00 00 00 00 2F 00 00 00 4B 00 00 00 09
                                AFTER  01 00 00 00 3D 00 00 00 5C 00 00 00 09
StateMachineHoistedLocalScopes  BEFORE 00 00 00 00 B6 00 00 00
                                AFTER  00 00 00 00 DC 00 00 00
```

Read the "after" column critically. Some changes are right, some are wrong:

- **Correct:** the sequence point offsets shifted. The yield and resume
  offsets moved from `0x2F`/`0x4B` to `0x3D`/`0x5C`. The hoisted scope grew
  from `0xB6` to `0xDC`, which is the new code size.
- **Debatable:** each point still marks the *original* instruction, so the
  probe (`IL_0000`-`IL_0005`) sits in front of line 6's point. A debugger
  stepping onto line 6 lands after the probe. That is harmless. But the
  probe's own IL now belongs to the **previous** point's range (or to none, at
  offset 0).
- **Wrong:** the first `LocalScope` now starts at `IL_0006`, not 0. That
  breaks the spec rule quoted in 4.2. The rewriter's library anchors each
  scope start to an instruction object. The probe was inserted *before* that
  instruction, so the scope no longer covers it.
- **Wrong:** the async stepping catch-handler field changed from `00 00 00 00`
  ("-1, none") to `01 00 00 00` ("offset 0"). A Cecil round trip with no
  instrumentation keeps `00 00 00 00`, so the change happens only once a
  `MoveNext` body is modified. We did not chase the root cause; the point is
  that you need a byte-level PDB diff to notice it at all.

ILVerify (chapter 7) passed this rewritten assembly. **ILVerify does not read
PDBs.** Nothing in the normal toolchain checks the PDB invariants. A
rewriter must check them itself, after every write: scope coverage, scope
nesting, offsets on instruction boundaries, offsets below the code size, one
`MethodDebugInformation` row per MethodDef, and a PDB ID that matches.

### Keeping the DLL and PDB paired

The safe order of operations:

```text
1. build the new DLL model and the new PDB model in memory
2. serialize the PDB with a zero ID
3. hash = SHA256(pdb bytes); id = BlobContentId.FromHash(hash)
4. patch id into the PDB's #Pdb stream
5. serialize the DLL with CodeView(id) and PdbChecksum(SHA256, hash)
6. (embedded: deflate the patched PDB into entry type 17 instead)
7. write both to temporary files in the OUTPUT directory, fsync, rename
8. re-open both from disk and verify: PDB ID matches, checksum matches
```

SRM's `PortablePdbBuilder` and `ManagedPEBuilder` implement steps 2-5 through
an "id provider" callback. That is how both Roslyn and F# do it.

> **What goes wrong if...** you write the DLL and then crash before the PDB?
> The DLL's CodeView entry names a PDB that does not exist. Any reader that
> falls back to "the `.pdb` next to the `.dll`" picks up the **old** PDB and
> maps offsets wrongly. Step 7's write-then-rename, plus step 8's
> verification, closes that gap.

---

## 4.9 Exercises

**1.** A sequence point blob begins `03 00 00 01 18 05`. What is the local
signature row, and what is the first point?

> *Answer.* Row 3. First point at `IL_0000`, `dLines = 0`, `dColumns = 1`,
> start line 0x18 = 24, start column 5: `(24,5)-(24,6)`. This is `Loop`'s
> opening brace.

**2.** Decode the signed compressed bytes `6A`, `1F` and `79`.

> *Answer.* `6A` = 106, low bit 0, so +53. `1F` = 31, low bit 1, so 15 - 64 =
> -49. `79` = 121, low bit 1, so 60 - 64 = -4.

**3.** Why can a hidden sequence point be encoded in exactly three bytes
(when its IL delta is small), but a visible one needs at least five?

> *Answer.* Hidden: `dIL`, `dLines = 0`, `dColumns = 0`, and nothing else.
> Visible: `dIL`, `dLines`, `dColumns`, `dStartLine`, `dStartColumn`. The
> `0, 0` pair is free to mean "hidden" because a visible point on a single
> line must have End Column > Start Column.

**4.** `MethodDebugInformation.Document` is 0 for a method with sequence
points. What must the blob contain, and why?

> *Answer.* An `InitialDocument` after the LocalSignature, because the
> method spans several documents. The rest uses document records
> (`dIL = 0`, then a row id) at each switch.

**5.** An instrumenter adds a probe class with 2 methods to an assembly with
70,000 MethodDefs, and forgets to update the `#Pdb` stream. What breaks?

> *Answer.* The `#Pdb` row count for MethodDef stays 70,000 while the DLL
> now has 70,002. Index widths do not change here (both counts are above
> 65,535), so every column still parses. But the PDB now describes a
> different DLL from the one it is paired with: its `TypeSystemTableRows`
> disagree with the DLL, and `MethodDebugInformation` no longer has exactly
> one row per MethodDef. A validator that cross-checks the pair (ours
> should) rejects it. Near the 65,536 boundary the index widths would change
> as well, and every column after the first such index would be misread.

**6.** A test suite gives 93.75% line coverage in Debug. Explain how the same
suite could give a different percentage in Release without any test change.

> *Answer.* Release drops the `nop` and sequence point for each brace and
> merges some points. Both the numerator and the denominator change. In our
> `Abs`, Debug has 5 coverable lines and Release has 3.

**7.** Line 21 (`x > 0 ? "pos" : x < 0 ? "neg" : "zero"`) is 100% line
covered by a single test. Which metric reveals the gap, and what does it
measure?

> *Answer.* Branch coverage. It counts the outcomes of the IL conditional
> branches attributed to that line. Here two branches give four outcomes, and
> one test exercises one of them.

**8.** Your PDB reader rejects every F# assembly with "LocalSignature row
out of range". What happened, and what is the right fix?

> *Answer.* F# writes the full StandAloneSig token (`0x11000002`) in the
> blob header instead of a row id. Since the header is redundant with the IL
> body's local signature, ignore it, as SRM does. Add an F# fixture that
> proves the reader accepts it.

**9.** After rewriting, ILVerify passes, the tests pass, and the debugger shows
no locals at the start of `Abs`. Which PDB rule did the rewriter break?

> *Answer.* The first LocalScope of each method must start at 0 and span the
> whole body. The rewriter left it starting at the original first instruction,
> after the inserted probe.

---

## 4.10 Checklist

Reading:

- [ ] Accept standalone and embedded (`MPDB` + Deflate) PDBs; refuse a DLL
      whose PDB ID does not match its CodeView entry.
- [ ] Verify `PdbChecksum` when present: SHA-256 of the PDB with its ID
      zeroed.
- [ ] Take index widths from the `#Pdb` row counts, not from the DLL.
- [ ] Decode sequence points with first-record, hidden-point and
      document-record handling; ignore the LocalSignature header (F#).
- [ ] Key every line by `(document, line)`, never by line alone.
- [ ] Treat hidden points (`0xFEEFEE`) as "no line".
- [ ] Use `StateMachineMethod` to attribute `MoveNext` to its kickoff method,
      and have a fallback for F#.

Defining coverage:

- [ ] Write down the line rule: probe per visible point; lines StartLine..EndLine;
      covered if any probe fired.
- [ ] Pin and record the build configuration (Debug).
- [ ] Report branch coverage separately, and never gate on it before fixtures
      exist.

Writing:

- [ ] Re-encode every sequence point blob of a changed method.
- [ ] Shift `LocalScope` ranges; keep the first scope at 0 covering the whole
      body.
- [ ] Shift `StateMachineHoistedLocalScopes` and
      `AsyncMethodSteppingInformation` blobs.
- [ ] Add `MethodDebugInformation` rows for added methods.
- [ ] Recompute row counts, PDB ID, CodeView and PdbChecksum; re-embed if the
      input was embedded.
- [ ] Write to temporary files, rename, re-read, and verify every PDB
      invariant. ILVerify does not do this for you.
