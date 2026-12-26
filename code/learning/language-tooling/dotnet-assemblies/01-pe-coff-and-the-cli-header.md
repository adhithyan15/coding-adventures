<!-- learning-concepts: clr-pe-file -->
# Chapter 1: PE/COFF And The CLI Header

A .NET `.dll` looks like a Windows DLL. Windows tools can open it. It even
contains a few bytes of x86 machine code. Yet almost none of that matters
to a modern .NET runtime. The part that matters is a small set of numbers,
called the **CLI header**. It points at a database of types (the
*metadata*) and at the bytecode of each method (the *IL*).

This chapter takes one real 4,096-byte DLL apart byte by byte. By the end
you should be able to answer three questions for any assembly:

1. Where is everything? Given a number found in a header, which byte of
   the file does it name?
2. Which numbers depend on which other bytes? If a tool changes one method
   body, what else becomes stale?
3. What does the .NET runtime actually check, and what does it ignore?

A coverage tool reads a compiled assembly, inserts probes into the IL, and
writes the assembly back out. Question 2 is the one it must get right.

> **Analogy.** Think of a DLL as a shipping container. The PE/COFF
> structure is the container: the steel box, its serial number, and the
> customs paperwork stuck on the door. Inside sits a sealed crate: the CLI
> metadata and IL. The port's crane (the operating-system loader) only
> reads the paperwork on the door. The customer (the .NET runtime) opens
> the crate. A rewriter repacks the crate, so it must also redo every piece
> of paperwork that describes the crate: sizes, positions, seals and
> fingerprints.

---

## 1.0 How To Follow Along

Every byte in this chapter comes from files built like this, with .NET SDK
9.0.118 (Roslyn `4.12.0-3.25609.5`; F# compiler `12.9.101.0`):

```sh
dotnet new classlib -lang "C#" -n TinyCs     # then replace Class1.cs
dotnet build TinyCs -c Release /p:Deterministic=true -o out/cs
```

`TinyCs.csproj` sets `ImplicitUsings`, `Nullable` and
`GenerateDocumentationFile` to `disable`/`false`. That keeps the metadata
small. The whole source is:

```csharp
namespace Tiny;

public class Counter
{
    private int _count;

    public int Add(int amount)
    {
        _count += amount;
        return _count;
    }

    public static string Greet() => "hi";
}
```

The F# twin, `TinyFs`, declares the same `Tiny.Counter`: a `let mutable`
field, an `Add` member and a static `Greet`.

| File | Bytes | SHA-256 (prefix) |
| --- | ---: | --- |
| `TinyCs.dll` (AnyCPU, Release, deterministic) | 4,096 | `d93c56393057248e…` |
| `TinyCs.pdb` | 10,448 | `497e427b1a5c2a5c…` |
| `TinyFs.dll` | 6,144 | `2c35d2d98792f09f…` |

A deterministic build stores the absolute path of the PDB (below the `obj/`
folder) inside the DLL. That path feeds the content hashes. So if you
rebuild in another folder, the GUIDs and timestamps will differ from those
shown here. Every *structure* and *offset* will match. Building twice in
the same folder gave byte-identical DLL and PDB files. That is
determinism working.

We also built variants of `TinyCs`. Each variant used its own
`IntermediateOutputPath` and `--no-incremental`. That matters: MSBuild's
incremental build does **not** notice a change of `PlatformTarget` or
`DebugType`. Our first attempt silently copied a stale DLL. The variants:

| Variant | Extra properties | What it shows |
| --- | --- | --- |
| `cs-x64` | `/p:PlatformTarget=x64` | PE32+, no import table, no stub, no `.reloc` |
| `cs-x86` | `/p:PlatformTarget=x86` | `32BITREQUIRED` CLI flag |
| `cs-signed` | `/p:SignAssembly=true /p:AssemblyOriginatorKeyFile=key.snk` | strong-name signature, non-zero PE checksum |
| `cs-embedded` | `/p:DebugType=embedded` | embedded portable PDB debug entry |
| `cs-nondet` | `/p:Deterministic=false` | real clock timestamp, padded PDB path |
| `cs-r2r` | `dotnet publish -r linux-x64 -p:PublishReadyToRun=true` | ReadyToRun native code |

The `.snk` key was generated without Windows tools. We wrote a 1024-bit
RSA key in the CryptoAPI `PRIVATEKEYBLOB` layout: an 8-byte `BLOBHEADER`
(`07 02 00 00 00 24 00 00`), then `"RSA2"`, the bit length, the public
exponent, and the key components in little-endian order.

Two independent decoders cross-checked every number:

* A from-scratch Python decoder, written from ECMA-335 and the PE format
  documentation.
* A small console app that prints what `System.Reflection.Metadata`
  (`PEReader`, `MetadataReader`) sees.

Neither depends on the repository's `clr-pe-file`. Section 1.17 then
compares `clr-pe-file` against them.

**Sources.** ECMA-335 6th edition, Partition II (cited as II.x.y). The
Microsoft "PE Format" specification (cited as *PE spec*). The dotnet/runtime
repository (cited by path): `src/coreclr/inc/corhdr.h`,
`docs/design/specs/PE-COFF.md`,
`docs/design/specs/PortablePdb-Metadata.md`, and
`src/libraries/System.Reflection.Metadata/src/System/Reflection/…`.

---

## 1.1 The Map

Here is all of `TinyCs.dll`. The file offsets are positions in the file
on disk. RVAs ("relative virtual addresses") are positions in memory,
measured from the place where the image is loaded.

```text
 file offset                                               RVA (in memory)
 0x0000 +------------------------------------------+
        | MS-DOS header (64 B)  "MZ" ... e_lfanew  |
 0x0040 | MS-DOS stub program (64 B)               |
 0x0080 | "PE\0\0" signature (4 B)                 |
 0x0084 | COFF file header (20 B)                  |
 0x0098 | Optional header, PE32 (224 B)            |
        |   ... 16 data directories at 0x00F8      |
 0x0178 | Section table: 3 x 40 B                  |
 0x01F0 | (zero padding up to FileAlignment)       |
 0x0200 +== .text =================================+  0x2000
        | IAT (8 B)                                |  0x2000
 0x0208 | CLI header (72 B)                        |  0x2008
 0x0250 | IL method bodies (37 B + 3 B pad)        |  0x2050
 0x0278 | Metadata ("BSJB" root + 5 streams)       |  0x2078
 0x0770 | Debug directory (3 x 28 B)               |  0x2570
 0x07C4 | CodeView "RSDS" record                   |  0x25C4
 0x083C | PDB checksum record                      |  0x263C
 0x0863 | Import directory + ILT + names           |  0x2663
 0x08B6 | x86 entry stub: jmp [_CorDllMain]        |  0x26B6
 0x08BC | (zero padding to 0x800 bytes of raw data)|
 0x0A00 +== .rsrc =================================+  0x4000
        | Win32 resources: VS_VERSIONINFO          |
 0x0E00 +== .reloc ================================+  0x6000
        | one base-relocation block (12 B)         |
 0x1000 +------------------------------------------+  (image size 0x8000)
```

Notice two different strides. On disk, sections start at multiples of
0x200 (`FileAlignment`). In memory, they start at multiples of 0x2000
(`SectionAlignment`). The rest of this chapter explains every box.

---

## 1.2 The MS-DOS Header And Stub

```text
00000000: 4d5a 9000 0300 0000 0400 0000 ffff 0000  MZ..............
00000010: b800 0000 0000 0000 4000 0000 0000 0000  ........@.......
00000020: 0000 0000 0000 0000 0000 0000 0000 0000  ................
00000030: 0000 0000 0000 0000 0000 0000 8000 0000  ................
00000040: 0e1f ba0e 00b4 09cd 21b8 014c cd21 5468  ........!..L.!Th
00000050: 6973 2070 726f 6772 616d 2063 616e 6e6f  is program canno
00000060: 7420 6265 2072 756e 2069 6e20 444f 5320  t be run in DOS 
00000070: 6d6f 6465 2e0d 0d0a 2400 0000 0000 0000  mode....$.......
```

| Offset | Bytes | Field | Meaning |
| --- | --- | --- | --- |
| 0x00 | `4d 5a` | `e_magic` | ASCII `MZ`. Every PE file starts with it. |
| 0x02–0x3B | fixed | legacy DOS fields | ECMA II.25.2.1 gives these 60 bytes as a fixed pattern. Writers copy it verbatim. |
| 0x3C | `80 00 00 00` | `e_lfanew` | File offset of the PE signature: **0x80**. |
| 0x40–0x7F | `0e 1f ba 0e 00 b4 09 cd 21 b8 01 4c cd 21 …` | stub program | 16-bit code: `push cs; pop ds; mov dx,0x0E; mov ah,9; int 21h` (print the string at stub offset 0x0E, which is file 0x4E); `mov ax,0x4C01; int 21h` (exit with code 1). |

Only two things here matter to anyone today: `MZ` at offset 0, and the
32-bit little-endian `e_lfanew` at 0x3C.

**What goes wrong if…** a rewriter recomputes the header size and moves
the PE signature, but forgets `e_lfanew`? Every reader looks for `PE\0\0`
in the wrong place and rejects the file. The simplest correct policy is to
copy the first 0x80 bytes unchanged.

---

## 1.3 The PE Signature And COFF File Header

```text
00000080: 5045 0000 4c01 0300 15d5 669d 0000 0000  PE..L.....f.....
00000090: 0000 0000 e000 2220                      ......"
```

| Offset | Bytes | Field | Value |
| --- | --- | --- | --- |
| 0x80 | `50 45 00 00` | Signature | `PE\0\0` |
| 0x84 | `4c 01` | Machine | 0x014C = i386. AnyCPU IL assemblies say "i386" (II.25.2.2). |
| 0x86 | `03 00` | NumberOfSections | 3 |
| 0x88 | `15 d5 66 9d` | TimeDateStamp | 0x9D66D515. **Not a date.** See 1.13. |
| 0x8C | `00 00 00 00` | PointerToSymbolTable | 0 |
| 0x90 | `00 00 00 00` | NumberOfSymbols | 0 |
| 0x94 | `e0 00` | SizeOfOptionalHeader | 0xE0 = 224 (PE32). A PE32+ file has 0xF0 = 240. |
| 0x96 | `22 20` | Characteristics | 0x2022 = `EXECUTABLE_IMAGE` (0x0002) \| `LARGE_ADDRESS_AWARE` (0x0020) \| `DLL` (0x2000) |

`Machine` changes with the build:

| Build | Machine | Why |
| --- | --- | --- |
| AnyCPU, x86 | 0x014C (i386) | PE32 container |
| x64 | 0x8664 (AMD64) | PE32+ container |
| ReadyToRun for linux-x64 | **0xFD1D** | 0x8664 XOR 0x7B79 |

The ReadyToRun value surprised us. `src/coreclr/inc/pedecoder.h` defines
an `IMAGE_FILE_MACHINE_NATIVE_OS_OVERRIDE` per operating system: 0x7B79
for Linux, 0x4644 for Apple, 0xADC4 for FreeBSD, 0x1993 for NetBSD. A
ReadyToRun image built for Linux stores `AMD64 ^ 0x7B79 = 0xFD1D`. That
stops a Windows loader from mistaking Linux-targeted native code for its
own. A decoder that assumes `Machine ∈ {0x14C, 0x8664, 0xAA64}` would
reject a perfectly valid R2R assembly.

---

## 1.4 The Optional Header: PE32 Versus PE32+

The "optional" header is mandatory for images. Its first two bytes, the
*magic*, decide its layout.

```text
00000098: 0b01 3000 0008 0000 0006 0000 0000 0000
000000a8: b626 0000 0020 0000 0040 0000 0000 0010
000000b8: 0020 0000 0002 0000 0400 0000 0000 0000
000000c8: 0400 0000 0000 0000 0080 0000 0002 0000
000000d8: 0000 0000 0300 6085 0000 1000 0010 0000
000000e8: 0000 1000 0010 0000 0000 0000 1000 0000
```

(These are the same bytes as the earlier dump, re-wrapped to start at
0x98.)

| File off | Opt off | Size | Field | TinyCs value |
| --- | --- | --- | --- | --- |
| 0x98 | 0 | 2 | Magic | 0x010B = PE32 (0x020B would be PE32+) |
| 0x9A | 2 | 1+1 | Linker major.minor | 48.0 (0x30, the `PEHeaderBuilder` default; F# writes 8.0) |
| 0x9C | 4 | 4 | SizeOfCode | 0x800 (`.text` raw size) |
| 0xA0 | 8 | 4 | SizeOfInitializedData | 0x600 (`.rsrc` 0x400 + `.reloc` 0x200) |
| 0xA4 | 12 | 4 | SizeOfUninitializedData | 0 |
| 0xA8 | 16 | 4 | AddressOfEntryPoint | **0x26B6**, the x86 stub (1.8) |
| 0xAC | 20 | 4 | BaseOfCode | 0x2000 |
| 0xB0 | 24 | 4 | BaseOfData | 0x4000. **PE32 only.** |
| 0xB4 | 28 | 4 | ImageBase | 0x10000000. In PE32+ this field is 8 bytes and starts at opt off 24. |
| 0xB8 | 32 | 4 | SectionAlignment | 0x2000 |
| 0xBC | 36 | 4 | FileAlignment | 0x200 |
| 0xC0 | 40 | 2+2 | OS version | 4.0 |
| 0xC4 | 44 | 2+2 | Image version | 0.0 |
| 0xC8 | 48 | 2+2 | Subsystem version | 4.0 |
| 0xCC | 52 | 4 | Win32VersionValue | 0 |
| 0xD0 | 56 | 4 | SizeOfImage | 0x8000 = last section VA 0x6000 + 0x2000 |
| 0xD4 | 60 | 4 | SizeOfHeaders | 0x200 |
| 0xD8 | 64 | 4 | **CheckSum** | 0 (see 1.14) |
| 0xDC | 68 | 2 | Subsystem | 3 = Windows console (CUI) |
| 0xDE | 70 | 2 | DllCharacteristics | 0x8560 = HIGH_ENTROPY_VA 0x20 \| DYNAMIC_BASE 0x40 \| NX_COMPAT 0x100 \| NO_SEH 0x400 \| TERMINAL_SERVER_AWARE 0x8000 |
| 0xE0 | 72 | 4×4 | Stack/heap reserve/commit | 0x100000 / 0x1000 / 0x100000 / 0x1000 |
| 0xF0 | 88 | 4 | LoaderFlags | 0 |
| 0xF4 | 92 | 4 | NumberOfRvaAndSizes | 16 |
| 0xF8 | 96 | 16×8 | Data directories | 1.5 |

How PE32+ differs:

| | PE32 (`Magic` 0x10B) | PE32+ (`Magic` 0x20B) |
| --- | --- | --- |
| `BaseOfData` | present, opt off 24 | **absent** |
| `ImageBase` | 4 bytes at opt off 28 | 8 bytes at opt off 24 |
| stack/heap sizes | 4 × 4 bytes | 4 × 8 bytes |
| `NumberOfRvaAndSizes` | opt off 92 | opt off 108 |
| data directories | opt off 96 | opt off 112 |
| `SizeOfOptionalHeader` | 0xE0 | 0xF0 |
| Roslyn ImageBase seen | 0x10000000 | 0x180000000 |

Always find the section table at `optional_header_start +
SizeOfOptionalHeader`. Do not assume 224 or 240. The COFF header says how
big the optional header really is.

---

## 1.5 Data Directories

Each data directory is an `(RVA, Size)` pair of two 32-bit numbers.

```text
000000f8: 0000 0000 0000 0000 6326 0000 4f00 0000   [0] Export   [1] Import
00000108: 0040 0000 0803 0000 0000 0000 0000 0000   [2] Resource [3] Exception
00000118: 0000 0000 0000 0000 0060 0000 0c00 0000   [4] Certificate [5] BaseReloc
00000128: 7025 0000 5400 0000 0000 0000 0000 0000   [6] Debug    [7] Architecture
...
00000158: 0020 0000 0800 0000 0000 0000 0000 0000   [12] IAT     [13] DelayImport
00000168: 0820 0000 4800 0000 0000 0000 0000 0000   [14] CLR     [15] Reserved
```

| # | Name | TinyCs | Used by managed code? |
| --- | --- | --- | --- |
| 1 | Import | 0x2663 / 0x4F | yes: imports `mscoree.dll!_CorDllMain` (PE32 only) |
| 2 | Resource | 0x4000 / 0x308 | Win32 version resource (not .NET "managed resources") |
| 3 | Exception | – | only in ReadyToRun images (native unwind data) |
| 4 | Certificate | – | Authenticode. **Its "RVA" is a *file offset*.** (PE spec, "The Attribute Certificate Table") |
| 5 | BaseReloc | 0x6000 / 0xC | fixes the stub's absolute address |
| 6 | Debug | 0x2570 / 0x54 | CodeView, PDB checksum, Reproducible, embedded PDB |
| 12 | IAT | 0x2000 / 0x8 | the import address table the stub jumps through |
| 14 | CLR (a.k.a. COM descriptor) | 0x2008 / 0x48 | **the CLI header**: the entry door into .NET |

Directory 14 is what makes a PE file a .NET assembly. ECMA II.25.2.3.3
calls it the "CLI Header" directory. A file whose directory 14 is
`(0, 0)` is a native DLL.

---

## 1.6 Sections, RVAs And File Offsets

```text
00000178: 2e74 6578 7400 0000 bc06 0000 0020 0000  .text...........
00000188: 0008 0000 0002 0000 0000 0000 0000 0000
00000198: 0000 0000 2000 0060                      ........
000001a0: 2e72 7372 6300 0000 0803 0000 0040 0000  .rsrc...........
...
000001c8: 2e72 656c 6f63 0000 0c00 0000 0060 0000  .reloc..........
```

Each section header is 40 bytes:

| Off | Size | Field | `.text` | `.rsrc` | `.reloc` |
| --- | --- | --- | --- | --- | --- |
| 0 | 8 | Name | `.text` | `.rsrc` | `.reloc` |
| 8 | 4 | VirtualSize | 0x6BC | 0x308 | 0xC |
| 12 | 4 | VirtualAddress (RVA) | 0x2000 | 0x4000 | 0x6000 |
| 16 | 4 | SizeOfRawData | 0x800 | 0x400 | 0x200 |
| 20 | 4 | PointerToRawData | 0x200 | 0xA00 | 0xE00 |
| 24–35 | 12 | relocation/line-number fields | 0 | 0 | 0 |
| 36 | 4 | Characteristics | 0x60000020 | 0x40000040 | 0x42000040 |

Characteristics decode as follows. 0x20 = contains code, 0x40 =
initialized data, 0x20000000 = executable, 0x40000000 = readable, and
0x02000000 = discardable (`.reloc` can be thrown away after loading).

### Two alignments, two address spaces

> **Analogy.** A book printed on paper and the same book on an e-reader
> have different page numbers. The paper edition packs chapters tightly:
> `FileAlignment` = 0x200 bytes. The e-reader starts each chapter on a
> fresh 0x2000-byte "screen": `SectionAlignment`. An RVA is an e-reader
> page number. A file offset is a paper page number. To turn one into the
> other, you need the table of contents: the section table.

```text
   on disk (FileAlignment 0x200)          in memory (SectionAlignment 0x2000)
   0x000 headers                          0x0000 headers
   0x200 .text  (0x800 raw)   --------->  0x2000 .text  (0x6BC used, page-rounded)
   0xA00 .rsrc  (0x400 raw)   --------->  0x4000 .rsrc
   0xE00 .reloc (0x200 raw)   --------->  0x6000 .reloc
   0x1000 end of file                     0x8000 SizeOfImage
```

The conversion, written out carefully:

```python
def rva_to_file_offset(rva, sections):
    for s in sections:
        if s.virtual_address <= rva < s.virtual_address + s.virtual_size:
            delta = rva - s.virtual_address
            if delta >= s.size_of_raw_data:
                # The loader zero-fills this memory; no byte in the file backs it.
                raise ValueError("RVA lies in the section's zero-fill tail")
            return s.pointer_to_raw_data + delta
    raise ValueError("RVA is not inside any section")
```

A worked example. Directory 14 says the CLI header is at RVA 0x2008. That
falls in `.text` (0x2000 ≤ 0x2008 < 0x2000 + 0x6BC), so the delta is 0x8,
and the file offset is 0x200 + 0x8 = **0x208**.

Going back is the reverse: `rva = s.virtual_address + (offset -
s.pointer_to_raw_data)`.

The ReadyToRun build used `SectionAlignment` = `FileAlignment` = 0x200, but
it placed `.text` at RVA 0x10200 and file offset 0x200. So "RVA minus
0x1E00" is a coincidence of one file. Never hard-code it.

### What goes wrong if…

* **…you bound the section by `max(VirtualSize, SizeOfRawData)`.**
  `SizeOfRawData` is rounded up to `FileAlignment`. When `VirtualSize >
  SizeOfRawData` (an uninitialized tail), an RVA in that tail "maps" to
  file bytes that belong to the next section. You read garbage instead of
  zeros. See 1.17 for where the repo does this.
* **…a section grows past a `SectionAlignment` boundary.** Every later
  section must move to a higher RVA. Every RVA that points into them must
  change: data directories, the CLI header fields, MethodDef RVAs,
  FieldRVA RVAs, debug directory `AddressOfRawData`, the import table's
  internal RVAs, the base relocation, and the `OffsetToData` RVAs inside
  `.rsrc`. In our file `.rsrc` holds a resource data entry at file 0xA48
  whose value `58 40 00 00` is the RVA 0x4058. Moving `.rsrc` without
  patching it breaks the version resource.
* **…you forget `SizeOfImage`, `SizeOfCode` or `SizeOfInitializedData`.**
  Windows refuses to map an image whose `SizeOfImage` is smaller than its
  last section. The runtime's `PEReader` also checks section bounds.

---

## 1.7 Inside `.text`: The Roslyn Layout

`System.Reflection.Metadata`'s
`PortableExecutable/ManagedTextSection.cs` documents the order in which
Roslyn and the `ManagedPEBuilder` lay out `.text`:

> Import Address Table, COR Header, IL, Metadata, Managed Resource Data,
> Strong Name Signature, Debug Data (directory and extra info), Import
> Table, Name Table, Runtime Startup Stub, Mapped Field Data

Our file follows it exactly. There are no managed resources and no strong
name, so those blocks are empty:

| RVA | File | Block | Size |
| --- | --- | --- | --- |
| 0x2000 | 0x200 | IAT | 8 |
| 0x2008 | 0x208 | CLI header | 72 |
| 0x2050 | 0x250 | IL method bodies | 37 (+3 pad to 4) |
| 0x2078 | 0x278 | Metadata | 0x4F8 |
| 0x2570 | 0x770 | Debug directory + CodeView + PDB checksum | 0xF3 |
| 0x2663 | 0x863 | Import table, ILT, hint/name, DLL name | 0x4F + … |
| 0x26B6 | 0x8B6 | Entry stub `FF 25 <abs addr>` | 6 |

In the `RichCs` sample (introduced in Chapter 2), the "Mapped Field Data"
comes last. It holds the 32-byte initializer of a `static readonly int[]`,
at RVA 0x2E38 (a multiple of 8, as `MappedFieldDataAlignment = 8`
requires).

The F# compiler orders things differently: IAT, CLI header, IL (0x2050),
metadata (0x2084), managed resources (0x27C4), import table (0x2C33), stub
(0x2C8E), then the debug directory (0x2C94). **No reader may assume an
order.** Every block is found through a pointer.

---

## 1.8 The Import Table, The Stub And `.reloc`

PE32 IL images contain a tiny amount of x86 code. ECMA II.25.3.1 and
II.25.3.2 require it:

```text
00000200: 9726 0000 0000 0000                      IAT: [0x00002697, 0]
...
00000863: 8b26 0000 0000 0000 0000 0000 a526 0000  import descriptor:
00000873: 0020 0000                                  ILT=0x268B Name=0x26A5 IAT=0x2000
00000877: (20 zero bytes: terminating descriptor)
0000088b: 9726 0000 0000 0000                      ILT: [0x00002697, 0]
00000897: 0000 5f43 6f72 446c 6c4d 6169 6e00       hint 0, "_CorDllMain"
000008a5: 6d73 636f 7265 652e 646c 6c00            "mscoree.dll"
000008b6: ff25 0020 0010                           jmp dword ptr [0x10002000]
...
00000e00: 0020 0000 0c00 0000 b836 0000            reloc block: page 0x2000, size 12,
                                                     entry 0x36B8 = type 3 (HIGHLOW), offset 0x6B8
```

Read the jump: `0x10002000` = ImageBase 0x10000000 + IAT RVA 0x2000. That
is an *absolute* address. If Windows loads the image somewhere else, the
address is wrong. So `.reloc` lists RVA 0x2000 + 0x6B8 = 0x26B8, which is
exactly the 4 bytes after `FF 25`.

On Windows with .NET Framework, the OS loader runs `AddressOfEntryPoint`,
and the stub jumps into `mscoree.dll`. **Modern .NET never runs it.**
Proof from our own builds: the `x64` build has no import table, no
`.reloc`, and `AddressOfEntryPoint = 0`, and it loads and runs under .NET 9
exactly like the AnyCPU build. Roslyn emits the stub only for PE32
images.

**What goes wrong if…** a rewriter moves the stub (because `.text` grew)
and does not regenerate the import table, the IAT data directory,
`AddressOfEntryPoint` and the relocation entry? .NET (Core) users notice
nothing. .NET Framework on Windows crashes at load. Regenerate them as a
unit, or reuse a PE writer that does.

---

## 1.9 The CLI Header (`IMAGE_COR20_HEADER`)

```text
00000208: 4800 0000 0200 0500 7820 0000 f804 0000  H.......x ......
00000218: 0100 0000 0000 0000 0000 0000 0000 0000  ................
00000228: 0000 0000 0000 0000 ... (zeros) ...
00000248: 0000 0000 0000 0000
```

The layout comes from `src/coreclr/inc/corhdr.h` and ECMA II.25.3.3:

| File | Off | Size | Field | TinyCs |
| --- | --- | --- | --- | --- |
| 0x208 | 0 | 4 | `cb` | 72 (0x48): size of this header |
| 0x20C | 4 | 2 | MajorRuntimeVersion | 2 |
| 0x20E | 6 | 2 | MinorRuntimeVersion | 5 |
| 0x210 | 8 | 8 | **MetaData** (RVA, size) | 0x2078, 0x4F8 |
| 0x218 | 16 | 4 | **Flags** | 0x00000001 = ILONLY |
| 0x21C | 20 | 4 | **EntryPointToken** / EntryPointRVA | 0 (a library) |
| 0x220 | 24 | 8 | **Resources** (RVA, size) | 0, 0 |
| 0x228 | 32 | 8 | **StrongNameSignature** (RVA, size) | 0, 0 |
| 0x230 | 40 | 8 | CodeManagerTable | 0 (deprecated) |
| 0x238 | 48 | 8 | VTableFixups | 0 |
| 0x240 | 56 | 8 | ExportAddressTableJumps | 0 |
| 0x248 | 64 | 8 | **ManagedNativeHeader** | 0 (non-zero in ReadyToRun) |

### Flags

From `corhdr.h`, `enum ReplacesCorHdrNumericDefines`:

| Bit | Name | Meaning |
| --- | --- | --- |
| 0x00000001 | `COMIMAGE_FLAGS_ILONLY` | Only IL; no native code that needs the OS loader. |
| 0x00000002 | `COMIMAGE_FLAGS_32BITREQUIRED` | Must run in a 32-bit process. |
| 0x00000004 | `COMIMAGE_FLAGS_IL_LIBRARY` | Set by ReadyToRun (and old NGen) images. |
| 0x00000008 | `COMIMAGE_FLAGS_STRONGNAMESIGNED` | A strong-name signature is present (or claimed). |
| 0x00000010 | `COMIMAGE_FLAGS_NATIVE_ENTRYPOINT` | `EntryPointToken` is really an RVA to native code. |
| 0x00010000 | `COMIMAGE_FLAGS_TRACKDEBUGDATA` | Legacy. |
| 0x00020000 | `COMIMAGE_FLAGS_32BITPREFERRED` | With 0x2: "prefer 32-bit" (AnyCPU32BitPreferred). |

Flags we observed:

| Assembly | Flags | Decoded |
| --- | --- | --- |
| TinyCs (AnyCPU), TinyFs | 0x1 | ILONLY |
| TinyCs x86 | 0x3 | ILONLY \| 32BITREQUIRED |
| TinyCs signed | 0x9 | ILONLY \| STRONGNAMESIGNED |
| TinyCs ReadyToRun | 0x4 | IL_LIBRARY (ILONLY *cleared*) |
| FSharp.Core 9.0.101 (NuGet) | 0x9 | ILONLY \| STRONGNAMESIGNED, but the signature blob is **all zeros** ("public signing") |
| System.Reflection.Metadata 1.6.0 (NuGet) | 0x9 | real signature, verified in 1.14 |

**What goes wrong if…** a tool copies flags blindly? Loading the x86
build into a 64-bit .NET 9 process failed with `FileLoadException: The
assembly architecture is not compatible with the current process
architecture`. Flags are a contract with the loader. Keep them unless you
know exactly why you are changing them.

### EntryPointToken

For an `.exe`, this field holds the MethodDef token of `Main`, for example
`0x06000001`. Tokens are explained in Chapter 2. For a `.dll` it is 0. If
`NATIVE_ENTRYPOINT` is set, the same four bytes are an RVA instead. A
coverage rewriter that inserts or reorders MethodDef rows must remap this
token, just like any `call` instruction.

### Resources

This field points at **managed** resources (the ones
`Assembly.GetManifestResourceStream` returns). It is a different thing
from the Win32 `.rsrc` section. The blob is a concatenation of
`uint32 length` + data. The metadata `ManifestResource` table names each
one and gives its offset from the start of the blob. Our F# DLL has four:

| ManifestResource | Offset | Length | Content |
| --- | ---: | ---: | --- |
| `FSharpSignatureCompressedData.TinyFs` | 0x000 | 884 | raw DEFLATE → 2,581 bytes |
| `FSharpSignatureCompressedDataB.TinyFs` | 0x378 | 14 | DEFLATE → 42 bytes |
| `FSharpOptimizationCompressedData.TinyFs` | 0x390 | 198 | DEFLATE → 393 bytes |
| `FSharpOptimizationCompressedDataB.TinyFs` | 0x460 | 11 | DEFLATE → 17 bytes |

Older F# compilers named them `FSharpSignatureData.<asm>` and
`FSharpOptimizationData.<asm>`, uncompressed. F# 9 writes the
`…CompressedData…` names. A tool must recognise both. Entries start on
8-byte boundaries: 0x378 + 4 + 14 = 0x38A, rounded up to 0x390. These
blobs are how the F# compiler and its IntelliSense see F#-specific types
(records, unions, inline functions) of a referenced assembly. A rewriter
must copy the whole blob byte for byte and keep every `Offset` valid.

### StrongNameSignature

This is an `(RVA, size)` slot reserved inside `.text`. It is 128 bytes for
a 1024-bit key, at RVA 0x2614 in the signed variant. See 1.14.

### ManagedNativeHeader and ReadyToRun

In ReadyToRun (R2R) images this points at a `READYTORUN_HEADER` whose first
DWORD is 0x00525452 (`"RTR"`). In our build it was at RVA 0x30C00 (file
0xC00, in a `.data` section), size 0x94:
`52 54 52 00 | 0a 00 | 01 00 …`, which is signature `RTR\0`, MajorVersion
10, MinorVersion 1. (The format document's prose still says "3.1", so trust
the bytes.) `docs/design/coreclr/botr/readytorun-format.md` says the
metadata the COR header points to is "a full copy of the input IL and MSIL
metadata". The precompiled native code sits alongside it.

We tested what that means for a rewriter. In a copy of each DLL we
changed `Add`'s `add` opcode (0x58) to `sub` (0x59), and the user string
`"hi"` to `"ho"`. Then we loaded each copy in .NET 9:

| Patched file | `Add(5)` twice | `Greet()` |
| --- | ---: | --- |
| original AnyCPU | 10 | `hi` |
| patched AnyCPU | **−10** | `ho` |
| patched strong-name-signed | **−10** | `ho` |
| patched ReadyToRun | **10** (stale native code ran!) | `ho` |
| patched ReadyToRun with `DOTNET_ReadyToRun=0` | −10 | `ho` |

The R2R row is the most important result in this chapter. **If you insert
probes into the IL of a ReadyToRun image, the runtime keeps executing the
old precompiled code, and your probes never fire.** No error is reported.
A coverage tool must:

* refuse R2R input, or
* strip it: clear `ManagedNativeHeader`, clear `IL_LIBRARY`, restore
  `ILONLY`, drop the native sections, restore a plain `Machine`.

Instrumenting the pre-publish build output, which is IL-only, avoids the
problem entirely.

### VTableFixups and ExportAddressTableJumps

These two fields are used by mixed-mode C++/CLI images. Those images also
lack `ILONLY`. A coverage rewriter should refuse such input rather than
guess.

---

## 1.10 The Metadata Root ("BSJB")

The `MetaData` directory points at the metadata root. ECMA II.24.2.1
describes it:

```text
00000278: 4253 4a42 0100 0100 0000 0000 0c00 0000  BSJB............
00000288: 7634 2e30 2e33 3033 3139 0000 0000 0500  v4.0.30319......
00000298: 6c00 0000 a001 0000 237e 0000 0c02 0000  l.......#~......
000002a8: 0002 0000 2353 7472 696e 6773 0000 0000  ....#Strings....
000002b8: 0c04 0000 0800 0000 2355 5300 1404 0000  ........#US.....
000002c8: 1000 0000 2347 5549 4400 0000 2404 0000  ....#GUID...$...
000002d8: d400 0000 2342 6c6f 6200 0000            ....#Blob...
```

| File | Size | Field | Value |
| --- | --- | --- | --- |
| 0x278 | 4 | Signature | 0x424A5342, bytes `BSJB` (folklore: the initials of four early CLR developers) |
| 0x27C | 2 | MajorVersion | 1 |
| 0x27E | 2 | MinorVersion | 1 |
| 0x280 | 4 | Reserved | 0 |
| 0x284 | 4 | Length | 12: the version string's length, **padded to a multiple of 4** |
| 0x288 | 12 | Version | `v4.0.30319\0\0`. The text is 10 bytes; NUL padding makes 12. Still this value on .NET 9. |
| 0x294 | 2 | Flags | 0 |
| 0x296 | 2 | Streams | 5 |

Then come five **stream headers** (II.24.2.2). Each is: `uint32 Offset`
(relative to the **metadata root**, not the file), `uint32 Size`, and a
NUL-terminated ASCII name padded to a 4-byte boundary.

| Header at | Offset | Size | Name | Stream starts at file |
| --- | --- | --- | --- | --- |
| 0x298 | 0x06C | 0x1A0 | `#~` | 0x2E4 |
| 0x2A4 | 0x20C | 0x200 | `#Strings` | 0x484 |
| 0x2B8 | 0x40C | 0x008 | `#US` | 0x684 |
| 0x2C4 | 0x414 | 0x010 | `#GUID` | 0x68C |
| 0x2D4 | 0x424 | 0x0D4 | `#Blob` | 0x69C |

The last stream ends at 0x424 + 0xD4 = 0x4F8, which is exactly the
`MetaData` size in the CLI header. Each name's padding is visible:
`#~\0\0` takes 4 bytes; `#Strings\0` (9 bytes) is padded to 12.

The stream names you will meet:

| Name | What | Where |
| --- | --- | --- |
| `#~` | compressed ("optimized") metadata tables | every compiler-produced assembly |
| `#-` | uncompressed tables. They may contain `…Ptr` indirection tables and EnC tables. | Edit-and-Continue images, some obfuscators |
| `#Strings` | identifier strings, UTF-8, NUL-terminated | always |
| `#US` | "user strings": `ldstr` literals, UTF-16 | when code uses string literals |
| `#GUID` | 16-byte GUIDs | always (MVID) |
| `#Blob` | length-prefixed byte arrays: signatures, custom-attribute values, keys | always |
| `#Pdb` | PDB id, entry point, external table row counts | **portable PDB files** (`.pdb`), not DLLs |
| `#JTD` | marker: "all table indexes are 4 bytes" (minimal EnC delta) | EnC deltas only; honoured by `MetadataReader` |

Chapter 2 opens the streams.

**What goes wrong if…** a writer computes stream offsets relative to the
file instead of the root? Every heap lookup is off by 0x278 here. Names
and signatures decode as nonsense, and often without an exception.

---

## 1.11 Where Method Bodies Live

The MethodDef table (Chapter 2) gives every method an `RVA` column. For
`TinyCs`:

| Method | RVA | File | Header byte | Format |
| --- | --- | --- | --- | --- |
| `Add` | 0x2050 | 0x250 | `56` | tiny: 0x56 & 3 = 2; size = 0x56 >> 2 = 21 |
| `Greet` | 0x2066 | 0x266 | `1a` | tiny, size 6 |
| `.ctor` | 0x206D | 0x26D | `1e` | tiny, size 7 |

```text
00000250: 56                    tiny header, 21 bytes of IL follow
00000251: 02 02 7b 01000004     ldarg.0 ldarg.0 ldfld 0x04000001 (_count)
00000258: 03 58 7d 01000004     ldarg.1 add     stfld 0x04000001
0000025f: 02 7b 01000004 2a     ldarg.0 ldfld 0x04000001 ret
00000266: 1a                    tiny header, 6 bytes
00000267: 72 01000070 2a        ldstr 0x70000001 ("hi")  ret
0000026d: 1e                    tiny header, 7 bytes
0000026e: 02 28 0c00000a 2a     ldarg.0 call 0x0A00000C (Object::.ctor) ret
00000275: 00 00 00              pad so metadata starts 4-aligned at 0x278
```

The method header formats (ECMA II.25.4) are:

```text
tiny  (1 byte):  [ code size (6 bits) | 1 0 ]           max 63 bytes of IL,
                                                         max stack 8, no locals, no EH
fat  (12 bytes): flags+size (2) | MaxStack (2) | CodeSize (4) | LocalVarSigTok (4)
                 low 12 bits flags: 0x3 fat, 0x8 MoreSects, 0x10 InitLocals
                 high 4 bits: header size in DWORDs (always 3)
```

Tiny bodies need no alignment, which is why `Greet` sits at an odd RVA.
**Fat headers must start on a 4-byte boundary.** Exception-handling
sections after the code must also start on a 4-byte boundary. The
`RichCs` method `Safe` (a try/catch/finally) shows both:

```text
00000328: 1b 30          flags 0x01B = fat|MoreSects|InitLocals, size 3 DWORDs
0000032a: 02 00          MaxStack 2
0000032c: 19 00 00 00    CodeSize 25
00000330: 02 00 00 11    LocalVarSigTok 0x11000002 (StandAloneSig row 2)
00000334: ... 25 bytes of IL ...
0000034d: 00 00 00       pad to 4
00000350: 01 1c 00 00    EH section: kind 0x01 (small EH table), 28 bytes = 4 + 2 clauses x 12
```

Some MethodDefs have **RVA 0**: interface and abstract methods, `extern`
and P/Invoke methods, and the runtime-implemented `Invoke`, `BeginInvoke`
and `EndInvoke` of delegates. They have no body at all.

Chapter 3 decodes IL, branches and exception handlers. For this chapter,
the layout facts are what matter:

* Bodies live in `.text`, between the CLI header and the metadata.
* They are found only through MethodDef RVAs.
* Tiny bodies are packed tightly.

A rewriter that lengthens one body must therefore re-lay-out the whole IL
area, which moves the metadata. That changes `MetaData.RVA`, every
MethodDef RVA after it, and everything Section 1.6 listed.

---

## 1.12 The Debug Directory

```text
00000770: 0000 0000 a602 8fb3 0001 4d50 0200 0000  entry 0
00000780: 7800 0000 c425 0000 c407 0000
0000078c: 0000 0000 0000 0000 0100 0000 1300 0000  entry 1
0000079c: 2700 0000 3c26 0000 3c08 0000
000007a8: 0000 0000 0000 0000 0000 0000 1000 0000  entry 2
000007b8: 0000 0000 0000 0000 0000 0000
```

Each entry is 28 bytes (PE spec, "Debug Directory"):

| Off | Size | Field | Entry 0 | Entry 1 | Entry 2 |
| --- | --- | --- | --- | --- | --- |
| 0 | 4 | Characteristics | 0 | 0 | 0 |
| 4 | 4 | TimeDateStamp | 0xB38F02A6 | 0 | 0 |
| 8 | 2 | MajorVersion | 0x0100 | 1 | 0 |
| 10 | 2 | MinorVersion | 0x504D (`"PM"`) | 0 | 0 |
| 12 | 4 | Type | 2 = CodeView | 19 = PdbChecksum | 16 = Reproducible |
| 16 | 4 | SizeOfData | 0x78 | 0x27 | 0 |
| 20 | 4 | AddressOfRawData (RVA) | 0x25C4 | 0x263C | 0 |
| 24 | 4 | PointerToRawData (**file offset**) | 0x7C4 | 0x83C | 0 |

Every entry stores **both** an RVA and a file offset for its data. A
rewriter that moves `.text` content must update both.

**CodeView (type 2).** The format is in `docs/design/specs/PE-COFF.md`.
`MinorVersion` 0x504D means "portable PDB".

```text
000007c4: 5253 4453                                 "RSDS"
000007c8: 04ff 6393 9231 2d41 8030 8d5d e4c7 6a8a   GUID {9363ff04-3192-412d-8030-8d5de4c76a8a}
000007d8: 0100 0000                                 Age = 1
000007dc: 2f74 6d70 ... 2f54 696e 7943 732e 7064 6200   UTF-8 path to TinyCs.pdb, NUL-terminated
```

For a portable PDB, the 16-byte GUID followed by the entry's 4-byte
`TimeDateStamp` (0xB38F02A6) forms the **PDB ID**. The `.pdb` file stores
the same 20 bytes at the start of its `#Pdb` stream. That match is how a
debugger knows a PDB belongs to this DLL.

**PDB Checksum (type 19):** `"SHA256\0"` followed by 32 hash bytes.

```text
0000083c: 5348 4132 3536 00                         "SHA256\0"
00000843: 04ff 6393 9231 2de1 8030 8d5d e4c7 6a8a   SHA-256 of the PDB, with its
00000853: a602 8fb3 57ee 0365 92c2 c777 c93f fec5     20-byte PDB ID zeroed
```

Look closely: the first 16 hash bytes *are* the PDB GUID, except that one
nibble was forced (`2de1` → `2d41`, the GUID version nibble), and hash bytes
16–19 *are* the stamp `a6 02 8f b3`. Section 1.13 explains why.

**Reproducible (type 16)** has no data. `PE-COFF.md` says: "All fields of
the entry, but Type shall be zero." It only declares that the file is
deterministic.

**Embedded portable PDB (type 17)**, from the `cs-embedded` variant:

```text
debug[3] type 17, MajorVersion 0x0100, MinorVersion 0x0100, SizeOfData 0x17A9,
         RVA 0x262A, file 0x82A
data:    "MPDB" (4D 50 44 42), uint32 uncompressed size, raw DEFLATE of the whole .pdb
```

With an embedded PDB, Roslyn's CodeView path shrinks to just `TinyCs.pdb`.
Also note the data starts at an odd RVA (0x262A). There is no alignment
promise here either.

**Non-deterministic builds** look different:

* The PE `TimeDateStamp` is a real Unix time. Ours decoded to the build
  day.
* There is no Reproducible entry.
* The CodeView record is **284** bytes, not 120. Roslyn pads the path to
  260 bytes (Windows `MAX_PATH`) so that later tools can patch the path in
  place. In Roslyn's `PeWriter.cs`: `isDeterministic ? pdbPathOpt :
  PadPdbPath(pdbPathOpt)`.

---

## 1.13 Identity: MVID, Timestamp And PDB ID

Three identity values live in an assembly:

| Value | Where | What tools use it for |
| --- | --- | --- |
| MVID (module version id) | `#GUID` heap, via the `Module` table row | Distinguishes builds of a module. Debuggers, Edit-and-Continue, incremental build caches and reference-assembly checks key off it. |
| COFF `TimeDateStamp` | file offset 0x88 | Symbol servers key Windows images by (timestamp, SizeOfImage). |
| PDB ID = CodeView GUID + stamp | debug directory | matching the DLL to its `.pdb` |

`PE-COFF.md` says of deterministic files: "the value of field
TimeDateStamp … is derived from a hash of the file content. The algorithm
used to calculate this value is an implementation detail of the tool."
So we reverse-engineered it for both compilers and checked it against the
bytes.

### Roslyn (C#), verified

`System.Reflection.Metadata/BlobContentId.cs`, method `FromHash`, turns a
hash into a `(Guid, Stamp)` pair:

```text
guid  = hash[0..16], then
          byte 7: high nibble forced to 4      (RFC 4122 "version 4")
          byte 8: top two bits forced to 10    (RFC 4122 variant)
stamp = 0x80000000 | uint32_le(hash[16..20])   (top bit set "so tools don't
                                               mistake it for a real date")
```

Roslyn's `PeWriter.cs` passes `SHA-256(content)` as the hash. Here,
`content` is the finished PE image with these fields still zero:

* the COFF `TimeDateStamp`;
* the MVID slot in `#GUID`;
* the strong-name signature blob;
* the PE `CheckSum`.

After hashing, Roslyn patches in the MVID and the stamp. We checked this
with Python:

```python
d = bytearray(dll)
d[0x88:0x8C]   = b"\0" * 4     # COFF TimeDateStamp
d[0x68C:0x69C] = b"\0" * 16    # Module.Mvid -> #GUID index 1
h = hashlib.sha256(d).digest()
# FromHash(h) -> stamp 0x9D66D515, MVID 1012f6f3-e286-4ca8-a9a2-4b48d065110a  == stored
```

For the strong-name-signed variant the same check passes only if we also
zero the 128-byte signature and the checksum. That shows the ID is
computed *before* signing.

The PDB is handled the same way: PDB ID = `FromHash(SHA-256(pdb with its
20-byte id zeroed))`, and the PdbChecksum entry stores that same SHA-256.
Our recomputation gave
`04FF639392312DE1…C93FFEC5` and `{9363ff04-3192-412d-8030-…}` / 0xB38F02A6.
Both match the bytes above.

The order of operations (Roslyn `PeWriter.WritePeToStream`):

```text
 1. serialize metadata + IL (MVID slot = zeros)
 2. serialize the PDB (PDB-id slot = zeros) --sha256--> PDB checksum
                                                     \--FromHash--> PDB ID (GUID, stamp)
 3. write debug directory: CodeView(PDB ID, path), PdbChecksum, Reproducible
 4. serialize the PE (stamp = 0, signature = 0, checksum = 0) --sha256--> FromHash
 5. patch MVID := guid, COFF TimeDateStamp := stamp
 6. strong-name sign (if requested), then compute PE CheckSum
```

### F#, verified (a different algorithm)

`dotnet/fsharp` `src/Compiler/AbstractIL/ilwrite.fs` hashes three pieces
separately and then hashes the results:

```text
id    = SHA-256( SHA-256(IL code) ‖ SHA-256(field data) ‖ SHA-256(metadata) )
MVID  = id[0..16]            (raw: NOT forced into RFC 4122 shape)
stamp = id[16..20] with bit 31 set
```

The metadata is hashed while the MVID slot holds a placeholder:
`04 03 02 01`, then a 4-byte "stable hash" of the module name
(Σ(i + byte), here `f4 03 00 00` for `TinyFs.dll`), then
`a7 45 03 83 04 03 02 01`. For `TinyFs.dll`, IL code = file 0x250–0x284
(52 bytes), field data = empty, and metadata = the 0x740-byte `BSJB`
block. The result was MVID `cf058b40369d74db91e880679a6d7b3b` and stamp
0xAC1455A4, both equal to the stored values. A tell-tale sign: the F#
MVID `408b05cf-9d36-db74-…` has version nibble `d`. It is not a v4 GUID.

### What this means for a rewriter

Every one of these values becomes "wrong" as soon as you change a byte.

* **MVID.** The runtime does not check it. But tools that cache by MVID
  would confuse the instrumented and original modules. Generate a new one.
  For reproducible instrumentation, derive it from the *output* content
  with the Roslyn recipe: zero the slots, hash, patch.
* **COFF TimeDateStamp.** Derive it the same way. Keep bit 31 set, so
  nobody mistakes it for a date.
* **PDB ID, CodeView and PdbChecksum.** If you rewrite IL, the old PDB's
  sequence-point offsets are wrong. Either rewrite the PDB too (new
  content, so a new PDB ID, a new checksum, and an updated CodeView
  record), or drop the CodeView, PdbChecksum and embedded-PDB entries.
  Keeping the old PDB ID with a changed PDB makes debuggers display wrong
  lines. That is worse than having no PDB.
* **Reproducible entry.** Keep it only if your output is itself
  deterministic (no clock, no random GUIDs, no machine paths).

---

## 1.14 Checksum, Strong Names And Authenticode

### The PE checksum

The checksum algorithm is in the PE spec, and in
`PEBuilder.CalculateChecksum`. Add the file up as little-endian 16-bit
words, skipping the 4-byte `CheckSum` field. Fold the carry back in after
each word. Then add the file length.

```python
def pe_checksum(d, checksum_off):
    data = d[:checksum_off] + b"\0\0\0\0" + d[checksum_off + 4:]
    s = 0
    for (w,) in struct.iter_unpack("<H", data):     # file length is even
        s += w
        s = (s & 0xFFFF) + (s >> 16)
    s = (s & 0xFFFF) + (s >> 16)
    return (s + len(d)) & 0xFFFFFFFF
```

Unsigned Roslyn output stores 0. The strong-name-signed variant stores
0x3EE9, and our function reproduced 0x3EE9. Windows checks the checksum
only for kernel-mode drivers and a few system DLLs. The .NET runtime does
not check it. Still: **if the input had a non-zero checksum, recompute
it**. A stale one is a visible "this file was tampered with" sign.

### Strong-name signatures

A strong name is an RSA signature over most of the file. Here is what we
verified on `cs-signed`, and also on Microsoft's own
`System.Reflection.Metadata.dll` 1.6.0 from NuGet:

* **Public key.** `Assembly.PublicKey` (a `#Blob`; ECMA II.6.2.1.3
  "originator's public key") holds a `PublicKeyBlob`: `SigAlgId` 0x2400
  (RSA sign), `HashAlgId` 0x8004 (SHA-1),
  `cbPublicKey` 148, then a CryptoAPI `PUBLICKEYBLOB` (`06 02 00 00 00 24
  00 00`, `"RSA1"`, bit length 1024, exponent 65537, modulus in
  little-endian order).
* **Signature.** At `StrongNameSignature` (RVA 0x2614 → file 0x814),
  128 bytes, RSA PKCS#1 v1.5 over SHA-1, stored **byte-reversed**
  (little-endian).
* **What is hashed.** Implemented in `PEBuilder.GetContentToSign`:
  * the PE headers *without* their alignment padding: bytes 0 up to the
    end of the section table, 0x1F0 here;
  * then every section's raw data in address order;
  * **skipping** the signature blob itself;
  * with the `CheckSum` field and the Certificate data-directory entry
    treated as zero. (Both are written after signing.)
* **Public key token.** The last 8 bytes of SHA-1(public-key blob),
  reversed. `System.Reflection.Metadata.dll` gave `b03f5f7f11d50a3a`, the
  familiar Microsoft token.

Then we patched the IL of the signed DLL (Section 1.9's experiment). .NET 9
loaded it and ran the modified code without complaint. **.NET (Core) does
not validate strong-name signatures.** .NET Framework does, in partial
trust or when bypass is turned off.

`FSharp.Core.dll` 9.0.101 from NuGet carries `STRONGNAMESIGNED` with a
128-byte signature slot that is all zeros: it is "public-signed". So a
coverage tool:

* must not refuse an assembly because its signature does not verify;
* should keep the `Assembly.PublicKey` and the flag, so that the assembly
  identity (name + token) still matches what referencing assemblies expect;
* should either re-sign, when given the private key, or document that the
  instrumented assembly's signature is invalid. That is harmless on .NET 5+
  and fatal on .NET Framework in partial trust.

### Authenticode

`System.Reflection.Metadata.dll` 1.6.0 also carries an Authenticode
signature. In that file:

* Data directory 4 says `(0x88C00, 0x3E90)`. 0x88C00 is a **file
  offset**, exactly where the last section ends.
* The `WIN_CERTIFICATE` there has revision 0x0200 and type 2 (PKCS#7
  SignedData).
* It runs to the end of the file. It is not inside any section and is
  never mapped into memory.

The Authenticode hash (PE spec, "Appendix A: Calculating Authenticode PE
Image Hash") excludes the checksum, the certificate directory entry and the
certificate table. So you can add an Authenticode signature *after* the
strong-name signature, which is what Microsoft's build does. **Any IL
change invalidates Authenticode.** A rewriter has two options:

* remove the certificate: zero directory 4 and truncate the file at its
  offset;
* or leave it, knowing that `signtool verify` and Windows policy will
  report tampering.

It must never append new sections *after* the certificate, because a file
offset that points into the middle of section data is malformed.

---

## 1.15 C# Versus F# At This Level

| Aspect | `TinyCs.dll` (Roslyn) | `TinyFs.dll` (fsc) |
| --- | --- | --- |
| COFF Characteristics | 0x2022: DLL, EXECUTABLE, LARGE_ADDRESS_AWARE | 0x2102: DLL, EXECUTABLE, **32BIT_MACHINE** |
| ImageBase | 0x10000000 | 0x00400000 |
| Linker version | 48.0 | 8.0 |
| DllCharacteristics | 0x8560 (includes TERMINAL_SERVER_AWARE) | 0x0560 |
| `.text` order | IAT, CLI hdr, IL, metadata, debug, imports, stub | IAT, CLI hdr, IL, metadata, **managed resources**, imports, stub, debug |
| Managed resources | none | 4 `FSharp…CompressedData…` blobs (DEFLATE) |
| PdbChecksum entry stamp | 0 | 0xF36FA930 (the PDB stamp) |
| Reproducible entry | all zero but `Type` | `Type` 16, size 0, but **RVA 0x2E10 / file 0x1010 non-zero**. That contradicts `PE-COFF.md`, so a strict validator would reject it. |
| Deterministic MVID | RFC 4122 v4-shaped, SHA-256 of whole image | raw SHA-256 of three sub-hashes |
| Extra TypeDefs | none | `<StartupCode$TinyFs>.$Library`, `…AssemblyAttributes`, `…AssemblyInfo` |
| AssemblyRefs | `System.Runtime` | `System.Runtime`, **`FSharp.Core`** |
| `Assembly.Flags` | 0 | 0x8000 = `afEnableJITcompileTracking` (`corhdr.h`) |
| Field for `count` | `_count`, private (flags 0x1) | `count`, assembly-internal (flags 0x3) |
| `Sorted` mask | 0x000016003301FA00 | 0x000002003301FA00 (does *not* claim GenericParam / GenericParamConstraint sorted) |

The lesson: **do not fingerprint "a .NET DLL" by one compiler's habits.**
Read through pointers, accept any order, and write only what the
specification promises.

---

## 1.16 What Goes Wrong If… (Summary)

| You change… | …and forget | Symptom |
| --- | --- | --- |
| IL size | MethodDef RVAs after the change | `BadImageFormatException` or `InvalidProgramException`, or silently running the wrong method's bytes |
| `.text` size past a 0x2000 boundary | later sections' RVAs, `SizeOfImage`, `.rsrc` internal RVAs | Windows refuses to map; Win32 version info corrupt |
| metadata position | CLI `MetaData` RVA/size | "Bad CLR header" at load |
| debug data position | `PointerToRawData` (file offset) | debugger cannot find the PDB; `PEReader.ReadDebugDirectory` throws |
| IL at all | PDB / CodeView / checksum | debugger shows wrong lines, or refuses the PDB |
| anything | MVID | tools cache the wrong module |
| a ReadyToRun image's IL | stripping R2R | **probes silently never run** |
| a signed file | re-signing | fine on .NET 5+; load failure on .NET Framework (partial trust) |
| an Authenticode-signed file | removing the certificate | "tampered" under Windows policy |
| PE32 `.text` layout | import table, IAT, stub, `.reloc` | .NET Framework crash at load; .NET Core unaffected |

---

## 1.17 The Repository's `clr-pe-file`, Measured

We ran `code/packages/python/clr-pe-file` (`src/clr_pe_file/pe_file.py`)
over our samples. PE-level observations:

| Line(s) | Finding | Evidence |
| --- | --- | --- |
| 259–265 | `rva_to_offset` bounds a section by `max(virtual_size, raw_size)`. RVAs in a zero-fill tail map into the next section's file bytes. | Code reading. None of our samples has `VirtualSize > SizeOfRawData`. Latent. |
| 237 | Reads data directory 14 without checking `NumberOfRvaAndSizes ≥ 15`. | Code reading; latent. |
| 269 | Treats `EntryPointToken` as a token even when `COMIMAGE_FLAGS_NATIVE_ENTRYPOINT` says it is an RVA. | Code reading; latent. |
| 700 | Calls `rva_to_offset(row.rva)` for **every** MethodDef. RVA 0 (abstract, interface, extern, delegate runtime methods) raises `RVA 0x0 does not map to any PE section`. | **Fails** on a one-line interface library and on a one-line delegate library. |
| – | Does not read the debug directory, `Resources`, `StrongNameSignature` or `ManagedNativeHeader`, and does not look at `IL_LIBRARY`. | It decoded the ReadyToRun DLL "successfully", with no hint that the IL is not what runs. |

Chapter 2 lists the metadata-level findings. In short, the decoder is fine
for the "Hello world" programs it was written for. It is **not** a safe
base for a rewriter without the fixes listed there.

---

## Exercises

1. **Q.** `e_lfanew` is 0x80. Where does the optional header start, and
   where is the section table in a PE32+ file with the same `e_lfanew`?
   **A.** Optional header = 0x80 + 4 + 20 = 0x98. In PE32+,
   `SizeOfOptionalHeader` = 0xF0, so the section table starts at
   0x98 + 0xF0 = 0x188. That is exactly what the `cs-x64` build shows.

2. **Q.** Convert the debug directory RVA 0x2570 to a file offset.
   **A.** It is in `.text` (0x2000 ≤ 0x2570 < 0x26BC). 0x200 + 0x570 =
   0x770.

3. **Q.** `TinyCs.dll`'s `.text` has `VirtualSize` 0x6BC and
   `SizeOfRawData` 0x800. Is RVA 0x2700 valid?
   **A.** No. It is past `VirtualSize`, inside file padding. A careful
   reader rejects it, even though file offset 0x900 exists.

4. **Q.** Why does the x64 build have no `.reloc` section?
   **A.** Its only absolute address would be the x86 entry stub's operand,
   and Roslyn emits no stub for PE32+. With no absolute addresses, there
   is nothing to relocate.

5. **Q.** A coverage tool changes one IL byte in an unsigned,
   deterministic, AnyCPU DLL with a separate PDB. List every header value
   that is now stale.
   **A.** MVID; COFF `TimeDateStamp`. The PDB's sequence points, if
   offsets move. Then the CodeView GUID and stamp, and the PdbChecksum, if
   the PDB is rewritten. `CheckSum` only if it was non-zero. If the
   length changes as well: the MethodDef RVAs, the metadata RVA, the debug
   directory pointers (RVA and file offset), the import table RVAs,
   `AddressOfEntryPoint`, the relocation, and possibly section sizes and
   `SizeOfImage`.

6. **Q.** How can you tell a ReadyToRun image from a plain IL image using
   only the CLI header?
   **A.** `Flags` has `IL_LIBRARY` (0x4) and `ManagedNativeHeader` is
   non-zero. Its target starts with `52 54 52 00` (`"RTR"`).

7. **Q.** The PE checksum of a 4,096-byte file sums 16-bit words. Why
   must the `CheckSum` field itself be skipped?
   **A.** Otherwise the checksum would depend on its own value. Skipping
   it (treating it as zero) makes the function well defined. Writers
   compute it last, after every other byte is final.

8. **Q.** Given the hash `h` of a deterministic Roslyn PE, what are the
   COFF stamp's bit 31 and the MVID's version nibble?
   **A.** Bit 31 is always 1. The version nibble (high nibble of GUID
   byte 7) is always 4.

9. **Q.** Why does a portable PDB ID combine a GUID with the CodeView
   entry's `TimeDateStamp`, instead of using the `Age` field like Windows
   PDBs?
   **A.** `PE-COFF.md`: for portable PDBs "Age shall be 1" and the
   "16B of the Guid concatenated with 4B of the TimeDateStamp" form the
   20-byte PDB ID stored in the `#Pdb` stream. Twenty hash-derived bytes
   identify the content better than a counter.

10. **Q.** The F# DLL's Reproducible entry has a non-zero
    `AddressOfRawData`. Should our writer copy that?
    **A.** No. Write the spec form (all fields zero except `Type`). A
    reader should *tolerate* the F# form, because real files contain it.

---

## Rewriter Checklist (PE/COFF Layer)

The coverage tool must preserve or recompute each item. Every item names
the evidence above.

- [ ] Copy the MS-DOS header and stub (0x00–0x7F) verbatim. Keep
      `e_lfanew` consistent with where `PE\0\0` actually is.
- [ ] Keep `Machine`, `Characteristics`, `Magic`, `ImageBase`,
      `DllCharacteristics` and `Subsystem` from the input (1.3, 1.4). Accept
      OS-override `Machine` values (0xFD1D …) on input.
- [ ] Find the section table via `SizeOfOptionalHeader`. Handle PE32 and
      PE32+.
- [ ] Recompute `SizeOfCode`, `SizeOfInitializedData`, `SizeOfImage`, every
      section's `VirtualSize`/`SizeOfRawData`/`PointerToRawData`/
      `VirtualAddress`, with `FileAlignment` and `SectionAlignment`
      respected.
- [ ] Re-point every RVA into moved content: data directories, CLI header
      fields, MethodDef RVAs, FieldRVA RVAs (keeping their alignment),
      debug entry RVAs **and** file offsets, import table internals,
      `AddressOfEntryPoint`, `.reloc` entries, and `.rsrc` data-entry RVAs.
- [ ] Regenerate the PE32 import table, IAT, `_CorDllMain` stub and its
      `.reloc` entry together, or omit all four for PE32+.
- [ ] Keep the CLI header `Flags`, except: refuse, or deliberately strip,
      `IL_LIBRARY`/`ManagedNativeHeader` (ReadyToRun). Refuse non-`ILONLY`
      (mixed-mode) input.
- [ ] Remap `EntryPointToken` if MethodDef row ids change. Respect
      `NATIVE_ENTRYPOINT`.
- [ ] Copy managed resources byte for byte (F# signature and optimization
      data live there). Keep `ManifestResource.Offset` valid and 8-byte
      aligned.
- [ ] Write a fresh MVID. Derive the COFF `TimeDateStamp` (bit 31 set) and
      MVID from a hash of the output, with those slots, the signature and
      the checksum zeroed. This gives reproducible output.
- [ ] Either rewrite the PDB (new PDB ID → CodeView GUID+stamp, new
      PdbChecksum, embedded-PDB blob) or remove the stale debug entries.
      Never leave an old PDB ID pointing at changed IL.
- [ ] Keep the Reproducible entry only if the rewrite itself is
      deterministic. Write it in spec form.
- [ ] Re-sign strong names when a key is supplied. Otherwise keep the
      public key and flag, and report that the signature is now invalid.
      Do not reject public-signed (zeroed) input.
- [ ] Remove or knowingly invalidate Authenticode. Never place data after
      the certificate table.
- [ ] Recompute `CheckSum` last if the input's was non-zero (or always:
      it is cheap).
