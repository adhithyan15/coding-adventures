<!-- learning-concepts: clr-pe-file -->
# Chapter 2: Metadata Tables, Heaps And Tokens

Chapter 1 ended at the metadata root: four bytes `BSJB`, a version string,
and five stream headers. This chapter opens those streams. They hold a
small **relational database**. It lists every type, method, field and
parameter the assembly defines, and every type and member it borrows from
other assemblies.

> **Analogy.** Picture a filing cabinet with one drawer per kind of thing:
> a TypeDef drawer, a MethodDef drawer, a Field drawer, and so on. Each
> drawer holds numbered cards (rows), starting at 1. Cards do not contain
> long text. Instead they say "the name is on page 0x189 of the name book"
> (the `#Strings` heap) or "the signature is item 0x21 in the blob book"
> (the `#Blob` heap). A **token** is a card's full address, such as
> "MethodDef drawer, card 3", written as one 32-bit number, `0x06000003`.
> IL code is full of tokens. Renumber the cards and every reference in
> every other drawer, and in every IL instruction, now points at the
> wrong card.

A coverage rewriter has to add a few cards: a type to hold the hit
counters, a field, perhaps a method. It must do so without breaking any
existing reference. That is the hard part of this chapter.

All bytes are from `TinyCs.dll`, built in Chapter 1 (§1.0). Larger
examples come from a second library, `RichCs.dll`, built the same way.
Its source:

```csharp
namespace Rich;
public interface IShape { double Area(); }
public abstract class Base { public abstract int Kind { get; } }
public sealed class Circle : Base, IShape
{
    public static readonly int[] Primes = { 2, 3, 5, 7, 11, 13, 17, 19 };
    private readonly double _r;
    public Circle(double r) { _r = r; }
    public double Area() => Math.PI * _r * _r;
    public override int Kind => 1;
    public event EventHandler Changed;
    public void Touch() => Changed?.Invoke(this, EventArgs.Empty);
    public class Nested { public string Hello() => "nested"; }
    public static T Identity<T>(T value) => value;
    public static int UseGeneric() => Identity<int>(42) + new List<int> { 1 }.Count;
    public static int Safe(int x)
    { try { return 10 / x; } catch (DivideByZeroException) { return -1; }
      finally { Console.WriteLine("done"); } }
    public static IntPtr Ptr(IntPtr p) => p;
    public delegate int Op(int a);
}
```

Every row in this chapter was cross-checked two ways: by our from-scratch
decoder, and by `System.Reflection.Metadata`'s `MetadataReader`
(`GetTableRowCount`, `GetTableRowSize`, `GetTableMetadataOffset`).

---

## 2.1 The `#~` Stream Header

The `#~` stream starts at file offset 0x2E4 (metadata root 0x278 + stream
offset 0x6C).

```text
000002e4: 0000 0000 0200 0001 5715 0000 0900 0000  ........W.......
000002f4: 00fa 0133 0016 0000 0100 0000 0d00 0000  ...3............
00000304: 0200 0000 0100 0000 0300 0000 0100 0000  ................
00000314: 0c00 0000 0b00 0000 0100 0000 0100 0000  ................
```

| File | Size | Field (ECMA II.24.2.6) | Value |
| --- | --- | --- | --- |
| 0x2E4 | 4 | Reserved | 0 |
| 0x2E8 | 1 | MajorVersion | 2 |
| 0x2E9 | 1 | MinorVersion | 0 |
| 0x2EA | 1 | **HeapSizes** | 0x00 |
| 0x2EB | 1 | Reserved | **1** (the spec says "always 1"; readers ignore it) |
| 0x2EC | 8 | **Valid** | 0x0000000900001557 |
| 0x2F4 | 8 | **Sorted** | 0x000016003301FA00 |
| 0x2FC | 4×n | **Rows** | one `uint32` per set bit of `Valid`: 1, 13, 2, 1, 3, 1, 12, 11, 1, 1 |
| 0x324 | … | the tables, back to back, in table-number order | |

### HeapSizes

| Bit | Meaning when set | Source |
| --- | --- | --- |
| 0x01 | `#Strings` indexes are 4 bytes (the heap is ≥ 2^16 bytes) | II.24.2.6 |
| 0x02 | `#GUID` indexes are 4 bytes | II.24.2.6 |
| 0x04 | `#Blob` indexes are 4 bytes | II.24.2.6 |
| 0x40 | **Extra data**: 4 extra bytes follow the row counts | not in ECMA. `MetadataReader.ReadMetadataTableHeader` skips them ("used by some obfuscators … honored by the native metadata reader"). |

All our samples have HeapSizes = 0: every heap is smaller than 64 KiB.
`MetadataSizes.cs` in System.Reflection.Metadata (SRM) treats a heap as
"small" when its size is ≤ 0xFFFF.

### Valid: which tables are present

Bit *n* is set when table *n* has at least one row.

```text
0x0000000900001557
  low dword 0x00001557 = bits 0,1,2,4,6,8,10,12 -> Module TypeRef TypeDef Field
                                                  MethodDef Param MemberRef CustomAttribute
  high dword 0x00000009 = bits 32,35            -> Assembly(0x20) AssemblyRef(0x23)
```

The row counts appear in the same bit order: Module 1, TypeRef 13,
TypeDef 2, Field 1, MethodDef 3, Param 1, MemberRef 12,
CustomAttribute 11, Assembly 1, AssemblyRef 1.

### Sorted: which tables claim to be sorted

```text
0x000016003301FA00 -> bits 9 InterfaceImpl, 11 Constant, 12 CustomAttribute,
  13 FieldMarshal, 14 DeclSecurity, 15 ClassLayout, 16 FieldLayout,
  24 MethodSemantics, 25 MethodImpl, 28 ImplMap, 29 FieldRVA,
  41 NestedClass, 42 GenericParam, 44 GenericParamConstraint
```

Roslyn sets these bits even for absent tables. F# writes
0x000002003301FA00. It leaves out GenericParam (42) and
GenericParamConstraint (44). Why the bit matters is explained in §2.9.

---

## 2.2 The Table Catalogue

| # | Table | Coverage rewriter's interest |
| --- | --- | --- |
| 0x00 | Module | MVID lives here; exactly one row |
| 0x01 | TypeRef | **adds** rows (helper types, attribute types) |
| 0x02 | TypeDef | **adds** a row (hit-counter type) |
| 0x03 | FieldPtr | only in `#-`; must understand or refuse |
| 0x04 | Field | **adds** a row (the hits array) |
| 0x05 | MethodPtr | only in `#-` |
| 0x06 | MethodDef | **adds** rows; **rewrites** RVAs of every instrumented body |
| 0x07 | ParamPtr | only in `#-` |
| 0x08 | Param | ownership runs from MethodDef |
| 0x09 | InterfaceImpl | sorted; referenced by CustomAttribute |
| 0x0A | MemberRef | **adds** rows (calls into helpers) |
| 0x0B | Constant | sorted |
| 0x0C | CustomAttribute | sorted; **adds** rows (e.g. `[CompilerGenerated]`) |
| 0x0D | FieldMarshal | sorted |
| 0x0E | DeclSecurity | sorted |
| 0x0F | ClassLayout | sorted |
| 0x10 | FieldLayout | sorted |
| 0x11 | StandAloneSig | local-variable signatures; **adds** or rewrites when probes need locals |
| 0x12 | EventMap | ownership runs |
| 0x13 | EventPtr | only in `#-` |
| 0x14 | Event | |
| 0x15 | PropertyMap | ownership runs |
| 0x16 | PropertyPtr | only in `#-` |
| 0x17 | Property | |
| 0x18 | MethodSemantics | sorted; points at MethodDefs |
| 0x19 | MethodImpl | sorted; points at MethodDefs |
| 0x1A | ModuleRef | |
| 0x1B | TypeSpec | generic instantiations, arrays |
| 0x1C | ImplMap | sorted (P/Invoke) |
| 0x1D | FieldRVA | sorted; static data in `.text` (keep aligned!) |
| 0x1E/0x1F | EncLog / EncMap | Edit-and-Continue only |
| 0x20 | Assembly | identity (name, version, public key) |
| 0x21/0x22 | AssemblyProcessor / AssemblyOS | obsolete; never emitted |
| 0x23 | AssemblyRef | **adds** a row (helper assembly, option B) |
| 0x24/0x25 | AssemblyRefProcessor / AssemblyRefOS | obsolete |
| 0x26 | File | multi-module assemblies |
| 0x27 | ExportedType | type forwarders |
| 0x28 | ManifestResource | F# signature/optimization blobs (§1.9) |
| 0x29 | NestedClass | sorted |
| 0x2A | GenericParam | sorted; referenced by other tables |
| 0x2B | MethodSpec | generic method instantiations |
| 0x2C | GenericParamConstraint | sorted |
| 0x30–0x37 | Document … CustomDebugInformation | portable-PDB tables (in `.pdb` files, or embedded) |

---

## 2.3 How Wide Is Each Column?

Rows have a fixed size within one file, but that size differs **between**
files. Every column that refers to something is 2 or 4 bytes. The choice
depends on how big the thing it refers to is.

**Rule 1. Heap index** (`#Strings`, `#GUID`, `#Blob`). 4 bytes if the
matching `HeapSizes` bit is set, else 2. `#US` is never indexed from a
table. Only IL refers to it, through `ldstr` tokens.

**Rule 2. Simple index into one table.** 2 bytes if that table has fewer
than 2^16 rows, else 4 (II.24.2.6).

**Rule 3. Coded index.** One column that can point into *one of several*
tables. The low `n` bits are a *tag* that says which table. The high bits
are the row number:

```text
coded value = (row << n) | tag
width       = 2 bytes if  max(rows of every table in the family) < 2^(16 - n)
              else 4 bytes
```

This is exactly what SRM's `MetadataSizes.IsReferenceSmall(tagBitSize,
tables…)` computes. The families (II.24.2.6), with their tags:

| Coded index | Bits | Tag → table | 2-byte limit |
| --- | --- | --- | --- |
| TypeDefOrRef | 2 | 0 TypeDef, 1 TypeRef, 2 TypeSpec | < 16,384 rows |
| HasConstant | 2 | 0 Field, 1 Param, 2 Property | < 16,384 |
| HasCustomAttribute | **5** | 0 MethodDef, 1 Field, 2 TypeRef, 3 TypeDef, 4 Param, 5 InterfaceImpl, 6 MemberRef, 7 Module, 8 DeclSecurity, 9 Property, 10 Event, 11 StandAloneSig, 12 ModuleRef, 13 TypeSpec, 14 Assembly, 15 AssemblyRef, 16 File, 17 ExportedType, 18 ManifestResource, 19 GenericParam, 20 GenericParamConstraint, 21 MethodSpec | **< 2,048** |
| HasFieldMarshal | 1 | 0 Field, 1 Param | < 32,768 |
| HasDeclSecurity | 2 | 0 TypeDef, 1 MethodDef, 2 Assembly | < 16,384 |
| MemberRefParent | 3 | 0 TypeDef, 1 TypeRef, 2 ModuleRef, 3 MethodDef, 4 TypeSpec | < 8,192 |
| HasSemantics | 1 | 0 Event, 1 Property | < 32,768 |
| MethodDefOrRef | 1 | 0 MethodDef, 1 MemberRef | < 32,768 |
| MemberForwarded | 1 | 0 Field, 1 MethodDef | < 32,768 |
| Implementation | 2 | 0 File, 1 AssemblyRef, 2 ExportedType | < 16,384 |
| CustomAttributeType | 3 | **2 MethodDef, 3 MemberRef** (0, 1, 4 unused) | < 8,192 |
| ResolutionScope | 2 | 0 Module, 1 ModuleRef, 2 AssemblyRef, **3 TypeRef** | < 16,384 |
| TypeOrMethodDef | 1 | 0 TypeDef, 1 MethodDef | < 32,768 |

Portable PDBs add `HasCustomDebugInformation`, which uses 5 bits and adds
Document, LocalScope, LocalVariable, LocalConstant and ImportScope to the
HasCustomAttribute list (`PortablePdb-Metadata.md`).

**Worked example: a TypeDef row in TinyCs.**

* Flags: 4 bytes.
* Name and Namespace: `#Strings` indexes, 2 bytes each.
* Extends: TypeDefOrRef. The largest of TypeDef 2, TypeRef 13 and
  TypeSpec 0 is < 16,384, so 2 bytes.
* FieldList: Field has 1 row, so 2 bytes.
* MethodList: MethodDef has 3 rows, so 2 bytes.

Total: 4 + 2 + 2 + 2 + 2 + 2 = **14 bytes**. `MetadataReader.GetTableRowSize`
agrees.

**The first width to overflow is HasCustomAttribute.** One table among 22
reaching 2,048 rows is enough to widen every CustomAttribute row from 6 to
8 bytes. 2,048 MethodDefs or MemberRefs is ordinary in a large assembly.
So if an input has 2,047 MethodDefs and the rewriter adds one more, the
**whole** `#~` stream changes shape. No row can be patched in place.
Rewriters must be able to re-serialize the tables from scratch.

---

## 2.4 Walking TinyCs's Tables Byte By Byte

```text
00000324: 0000 6501 0100 0000 0000 0600 db00 b101  Module | TypeRef[1]...
00000334: 0600 2d01 b101 0600 1d00 9e01 0f00 d101
00000344: 0000 0600 4800 4b01 0600 1401 7701 0600
00000354: a400 7701 0600 6100 7701 0600 7e00 7701
00000364: 0600 fb00 7701 0600 3100 7701 0600 c300
00000374: b101 0600 e001 7001 0000 0000 0100 0000  ...TypeRef[13] | TypeDef[1]
00000384: 0000 0100 0100 0100 1000 8901 fb01 3500  | TypeDef[2]
00000394: 0100 0100 0100 ed01 1e00 5020 0000 0000  | Field[1] | MethodDef[1]
000003a4: 8600 0a00 2100 0100 6620 0000 0000 9600
000003b4: e701 2600 0200 6d20 0000 0000 8618 9101
000003c4: 0600 0200 0000 0100 f401 0900 9101 0100  | Param[1] | MemberRef[1]
...
00000416: 2700 5b00 ca00 2e00 0b00 2a00 ...        CustomAttribute[1], [2] ...
00000458: 0480 0000 0100 0000 0000 0000 0000 0000  Assembly[1]
00000468: 0000 9701 0000 0900 0000 0000 0000 0000  | AssemblyRef[1] at 0x46E
00000478: 0000 1500 0e00 0000 0000                 (ends 0x482; 2 pad bytes)
```

### Module (0x00): 10 bytes, at 0x324

| Column | Type | Bytes | Value |
| --- | --- | --- | --- |
| Generation | u16 | `00 00` | 0 |
| Name | String | `65 01` | 0x165 → `"TinyCs.dll"` |
| Mvid | GUID | `01 00` | GUID #1 (1-based!) → `1012f6f3-e286-4ca8-a9a2-4b48d065110a` |
| EncId | GUID | `00 00` | null |
| EncBaseId | GUID | `00 00` | null |

### TypeRef (0x01): 6 bytes, 13 rows, at 0x32E

Columns: ResolutionScope (coded), TypeName (String), TypeNamespace
(String).

| Row | Bytes | ResolutionScope | Name |
| --- | --- | --- | --- |
| 1 | `06 00 db 00 b1 01` | 0x06 = row 1 << 2 \| tag 2 → AssemblyRef 1 | `System.Runtime.CompilerServices.CompilationRelaxationsAttribute` |
| 3 | `06 00 1d 00 9e 01` | AssemblyRef 1 | `System.Diagnostics.DebuggableAttribute` |
| **4** | `0f 00 d1 01 00 00` | 0x0F = row **3** << 2 \| tag **3** → **TypeRef 3** | `DebuggingModes`, namespace `""`: a *nested* type of TypeRef 3 |
| 13 | `06 00 e0 01 70 01` | AssemblyRef 1 | `System.Object` |

Row 4 is how metadata says `DebuggableAttribute.DebuggingModes`. A nested
type reference has an empty namespace, and its scope is its enclosing
TypeRef (tag 3). Section 2.14 shows that the repository decoder gets
exactly this case wrong.

### TypeDef (0x02): 14 bytes, 2 rows, at 0x37C

| Row | Flags | Name | Namespace | Extends | FieldList | MethodList |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | `00000000` | `<Module>` | `""` | `0000` nil | 1 | 1 |
| 2 | `01001000` = 0x00100001 Public \| BeforeFieldInit | `Counter` | `Tiny` | `3500` = 0x35 = 13 << 2 \| 1 → TypeRef 13 (`System.Object`) | 1 | 1 |

Row 1 is always `<Module>`, the pseudo-type that owns global fields and
methods. Its `.cctor`, if present, is the *module initializer*
(Ecma-335-Augments.md, "Module Initializer"). That is a tempting place for
a coverage tool to register its hit array, but see §2.11.

### Field (0x04): 6 bytes, at 0x398

`01 00 | ed 01 | 1e 00` means Flags 0x0001 (Private), Name `"_count"`, and
Signature blob 0x1E = `06 08` (FIELD, int32).

### MethodDef (0x06): 14 bytes, 3 rows, at 0x39E

| Row | RVA | ImplFlags | Flags | Name | Signature | ParamList |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | `50200000` 0x2050 | 0 | 0x0086 Public\|HideBySig | `Add` | 0x21 → `20 01 08 08` | 1 |
| 2 | `66200000` 0x2066 | 0 | 0x0096 +Static | `Greet` | 0x26 → `00 00 0e` | 2 |
| 3 | `6d200000` 0x206D | 0 | 0x1886 +SpecialName\|RTSpecialName | `.ctor` | 0x06 → `20 00 01` | 2 |

The RVA column is the bridge to Chapter 1 §1.11. `Greet` and `.ctor` both
say ParamList 2. Param has only 1 row, so both runs are empty (§2.8).

### Param (0x08): 6 bytes, at 0x3C8

`00 00 | 01 00 | f4 01` means Flags 0, Sequence 1 (the first parameter;
0 would mean the return value), and Name `"amount"`.

### MemberRef (0x0A): 6 bytes, 12 rows, at 0x3CE

Columns: Class (MemberRefParent, 3-bit tag), Name, Signature.

| Row | Class bytes | Decoded parent | Name | Signature |
| --- | --- | --- | --- | --- |
| 1 | `09 00` | 1 << 3 \| 1 → TypeRef 1 | `.ctor` | `20 01 01 08` instance void(int32) |
| 3 | `19 00` | TypeRef 3 | `.ctor` | `20 01 01 11 11` instance void(valuetype TypeRef 4) |
| 12 | `69 00` | 13 << 3 \| 1 → TypeRef 13 | `.ctor` | `20 00 01` (`System.Object::.ctor`, called by our `.ctor`) |

### CustomAttribute (0x0C): 6 bytes, 11 rows, at 0x416

| Row | Parent (HasCustomAttribute) | Type (CustomAttributeType) | Value blob |
| --- | --- | --- | --- |
| 1 | `27 00` = 1 << 5 \| 7 → **Module** 1 | `5b 00` = 11 << 3 \| 3 → MemberRef 11 | `01 00 0b 00 00 00 00 00` = RefSafetyRules(11) |
| 2 | `2e 00` = 1 << 5 \| 14 → **Assembly** 1 | `0b 00` → MemberRef 1 | `01 00 08 00 00 00 00 00` = CompilationRelaxations(8) |
| 3 | Assembly 1 | MemberRef 2 | `01 00 01 00 54 02 16 "WrapNonExceptionThrows" 01` |

Rows are **sorted by the Parent's coded value**: Module (0x27) comes
before Assembly (0x2E). The value blob always starts with the prolog
`01 00`. Then come the fixed constructor arguments, then a `uint16` count
of named arguments. Each named argument is 0x53 (FIELD) or 0x54
(PROPERTY), a type byte, a name, and a value (II.23.3). Notice that
custom-attribute blobs refer to types **by name** (for example, enum
types), not by token. Renumbering rows does not affect them.

### Assembly (0x20): 22 bytes, and AssemblyRef (0x23): 20 bytes

```text
Assembly:    04 80 00 00 | 01 00 00 00 00 00 00 00 | 00 00 00 00 | 00 00 | 97 01 | 00 00
             HashAlgId 0x8004 (SHA-1) | 1.0.0.0 | Flags 0 | PublicKey nil | "TinyCs" | Culture ""
AssemblyRef: 09 00 00 00 00 00 00 00 | 00 00 00 00 | 15 00 | 0e 00 | 00 00 | 00 00
             9.0.0.0 | Flags 0 | PublicKeyOrToken -> blob b03f5f7f11d50a3a | "System.Runtime" | "" | HashValue nil
```

The tables end at 0x482. The `#~` stream header said the stream is 0x1A0
bytes (0x2E4 + 0x1A0 = 0x484), so 2 bytes of zero padding follow. Streams
are 4-byte aligned.

---

## 2.5 More Tables, From RichCs

`RichCs.dll` has 23 tables. Their column layouts (II.22), with this
file's widths:

| Table | Columns | Row bytes |
| --- | --- | --- |
| InterfaceImpl 0x09 | Class (TypeDef idx), Interface (TypeDefOrRef) | 4 |
| ClassLayout 0x0F | PackingSize u16, ClassSize u32, Parent (TypeDef idx) | 8 |
| StandAloneSig 0x11 | Signature (Blob) | 2 |
| EventMap 0x12 | Parent (TypeDef idx), EventList (Event idx) | 4 |
| Event 0x14 | EventFlags u16, Name, EventType (TypeDefOrRef) | 6 |
| PropertyMap 0x15 | Parent (TypeDef idx), PropertyList (Property idx) | 4 |
| Property 0x17 | Flags u16, Name, Type (Blob) | 6 |
| MethodSemantics 0x18 | Semantics u16, Method (MethodDef idx), Association (HasSemantics) | 6 |
| TypeSpec 0x1B | Signature (Blob) | 2 |
| FieldRVA 0x1D | RVA u32, Field (Field idx) | 6 |
| NestedClass 0x29 | NestedClass (TypeDef idx), EnclosingClass (TypeDef idx) | 4 |
| GenericParam 0x2A | Number u16, Flags u16, Owner (TypeOrMethodDef), Name | 8 |
| MethodSpec 0x2B | Method (MethodDefOrRef), Instantiation (Blob) | 4 |

Selected decoded rows:

```text
InterfaceImpl[1]    Class=TypeDef 4 (Circle)  Interface=0x08 -> TypeDef 2 (IShape)
ClassLayout[1]      Packing=1 ClassSize=32 Parent=TypeDef 8 (__StaticArrayInitTypeSize=32)
StandAloneSig[1]    07 03 12 39 12 39 12 39   LOCAL_SIG, 3 locals of class EventHandler
StandAloneSig[2]    07 01 08                  LOCAL_SIG, 1 local int32   (used by Safe)
Property[1]         "Kind"  28 00 08          PROPERTY|HASTHIS, 0 params, int32
MethodSemantics[1]  0x0008 AddOn    Method 7 (add_Changed)     Association 0x2 -> Event 1
MethodSemantics[3]  0x0002 Getter   Method 2 (Base.get_Kind)   Association 0x3 -> Property 1
TypeSpec[1]         15 12 61 01 08            GENERICINST CLASS TypeRef 24 (List`1) <int32>
FieldRVA[1]         RVA 0x2E38  Field 4       (32 bytes: 02 00 00 00 03 00 00 00 05 ...)
NestedClass[1..3]   6 in 4 (Nested in Circle), 7 in 4 (Op in Circle), 8 in 5
GenericParam[1]     Number 0, Owner 0x15 = 10 << 1 | 1 -> MethodDef 10 (Identity), "T"
MethodSpec[1]       Method 0x1F -> MemberRef 15 (Interlocked.CompareExchange)  0a 01 12 39 <EventHandler>
MethodSpec[2]       Method 0x14 -> MethodDef 10 (Identity)                     0a 01 08    <int32>
```

The FieldRVA row is the `int[]` initializer: 32 bytes of data in `.text`,
copied into the array by `RuntimeHelpers.InitializeArray`. Its RVA must
point at the same bytes after rewriting. Ecma-335-Augments.md ("Rules for
IL Rewriters") adds a further rule. When a FieldRVA's data is used through
`RuntimeHelpers.CreateSpan<T>`, the RVA must stay naturally aligned for
`T`. The field's type (a locally defined struct) carries a ClassLayout
`PackingSize` that tells the rewriter the minimum alignment to keep.

---

## 2.6 Heaps

### `#Strings`: UTF-8, NUL-terminated, index = byte offset

```text
00000484: 003c 4d6f 6475 6c65 3e00 4164 6400 5379  .<Module>.Add.Sy
00000494: 7374 656d 2e52 756e 7469 6d65 0044 6562  stem.Runtime.Deb
```

Offset 0 is always the empty string. `"<Module>"` is at 1 and `"Add"` at
0xA. Any offset may be used, including one that lands **in the middle of**
a string. If `"Attribute"` were stored, `"DebuggableAttribute"` + 10 would
spell it. SRM's `MetadataBuilder` uses this: at serialization it sorts
strings by their *reversed* text (`SuffixSort`), and emits a string that
is a suffix of the previous one as a pointer into it. You can see the sort
order in TinyCs's heap. The last characters run in ascending order: `>`,
`d`, `e`, `e`, …, `g`, `l`, `m`, `n`, `r`, `r`, `s`, …, `t`, …, `y`.

Consequence: you cannot "delete" a string, and you cannot assume that
string offsets are string *starts*.

### `#US`: user strings for `ldstr`

```text
00000684: 00 05 6800 6900 00 00
          ^  ^  ^---------^  ^  ^ padding
          |  |  UTF-16LE "hi"|
          |  length 5        final byte 0
          empty entry at offset 0
```

Each entry is a compressed length, then UTF-16LE code units, then **one
extra byte**. The extra byte is 1 if any character has a non-zero high byte
or a low byte in 0x01–0x08, 0x0E–0x1F, 0x27, 0x2D or 0x7F; otherwise it
is 0 (II.24.2.4). The length counts the extra byte, so "hi" (4 bytes) has
length 5. The IL token for this string is `0x70` in the top byte, plus the
**byte offset** into `#US`: `ldstr 0x70000001`.

### `#GUID`: 16-byte slots, index **1-based**

```text
0000068c: f3f6 1210 86e2 a84c a9a2 4b48 d065 110a
          GUID index 1 = bytes 0..15 -> 1012f6f3-e286-4ca8-a9a2-4b48d065110a
```

Index *n* means bytes `(n-1)*16 … n*16`. Index 0 means "no GUID". This is
the only heap that is not byte-addressed.

### `#Blob`: compressed length + bytes

```text
0000069c: 00                    blob 0x00 = empty
0000069d: 04 20 01 01 08        blob 0x01: instance void (int32)
000006a2: 03 20 00 01           blob 0x06: instance void ()
000006a6: 05 20 01 01 11 11     blob 0x0A: instance void (valuetype TypeRef 4)
000006ac: 04 20 01 01 0e        blob 0x10: instance void (string)
000006b1: 08 b0 3f 5f 7f 11 d5 0a 3a   blob 0x15: public key token of System.Runtime
000006ba: 02 06 08              blob 0x1E: field int32
000006bd: 04 20 01 08 08        blob 0x21: instance int32 (int32)       = Add
000006c2: 03 00 00 0e           blob 0x26: static string ()             = Greet
```

### Compressed unsigned integers (II.23.2)

| Value range | Bytes | Bit pattern | Examples |
| --- | --- | --- | --- |
| 0x00–0x7F | 1 | `0bbbbbbb` | 0x03 → `03`; 0x7F → `7F` |
| 0x80–0x3FFF | 2 | `10bbbbbb bbbbbbbb` (big-endian) | 0x80 → `80 80`; 0x2E57 → `AE 57`; 0x3FFF → `BF FF` |
| 0x4000–0x1FFFFFFF | 4 | `110bbbbb` + 3 bytes (big-endian) | 0x4000 → `C0 00 40 00`; 0x1FFFFFFF → `DF FF FF FF` |

```python
def read_compressed_uint(b, i):
    x = b[i]
    if x & 0x80 == 0:    return x, 1
    if x & 0xC0 == 0x80: return ((x & 0x3F) << 8) | b[i+1], 2
    if x & 0xE0 == 0xC0: return ((x & 0x1F) << 24) | (b[i+1] << 16) | (b[i+2] << 8) | b[i+3], 4
    raise ValueError("0xE0..0xFF never starts a compressed integer")
```

Note the byte order. Compressed integers are **big-endian**. Table
columns and IL tokens are **little-endian**.

**Signed** compressed integers are used for array lower bounds in
signatures. Pick the smallest size that fits (7, 14 or 29 bits). Rotate
the two's-complement value left by one bit within that size, so the sign
bit lands in bit 0. Then encode as unsigned:

| Value | Encoding |
| --- | --- |
| 3 | `06` |
| −3 | `7B` |
| 64 | `80 80` |
| −64 | `01` |
| 8192 | `C0 00 40 00` |
| −8192 | `80 01` |

### Signatures inside blobs (enough to read this chapter)

The first byte is the calling convention or kind:

| Byte | Meaning |
| --- | --- |
| 0x00 | DEFAULT (static method) |
| 0x05 | VARARG |
| 0x06 | FIELD |
| 0x07 | LOCAL_SIG |
| 0x08 | PROPERTY |
| 0x0A | GENERICINST (MethodSpec instantiation) |
| flag 0x10 | GENERIC: a generic-parameter count follows *before* the parameter count |
| flag 0x20 | HASTHIS |
| flag 0x40 | EXPLICITTHIS |

Then come counts and types. Element types (II.23.1.16):

| Byte | Type | Byte | Type |
| --- | --- | --- | --- |
| 01 | VOID | 0F | PTR |
| 02 | BOOLEAN | 10 | BYREF |
| 03 | CHAR | 11 | VALUETYPE + TypeDefOrRefOrSpecEncoded |
| 04–0B | I1 U1 I2 U2 I4 U4 I8 U8 | 12 | CLASS + TypeDefOrRefOrSpecEncoded |
| 0C/0D | R4 / R8 | 13 | VAR (type generic parameter) |
| 0E | STRING | 14 | ARRAY |
| 15 | GENERICINST | 16 | TYPEDBYREF |
| 18/19 | I / U (`nint`/`nuint`, IntPtr) | 1B | FNPTR |
| 1C | OBJECT | 1D | SZARRAY |
| 1E | MVAR (method generic parameter) | 1F/20 | CMOD_REQD / CMOD_OPT |
| 41 | SENTINEL | 45 | PINNED (locals) |

`TypeDefOrRefOrSpecEncoded` is a TypeDefOrRef coded index (2-bit tag),
written as a *compressed integer* rather than a fixed-width column. In
TinyCs, `11 11` means valuetype, 0x11 = row 4 << 2 | tag 1 → TypeRef 4.

**This matters for rewriters.** Signature blobs contain row numbers of
TypeDef, TypeRef and TypeSpec. Renumber those tables and you must rewrite
every field, method, local, property, TypeSpec and MethodSpec signature
that mentions them.

---

## 2.7 Metadata Tokens

A token is a 32-bit value: **table number in the top byte, row number
(RID, 1-based) in the low 24 bits**.

```text
0x06000003  = MethodDef row 3 (.ctor)
0x04000001  = Field row 1 (_count)
0x0A00000C  = MemberRef row 12 (System.Object::.ctor)
0x11000002  = StandAloneSig row 2
0x70000001  = #US byte offset 1 (NOT a row: user strings are heap offsets)
0x02000000  = "nil" TypeDef (row 0)
```

In IL, tokens are stored little-endian after the opcode. `7b 01 00 00 04`
is `ldfld 0x04000001`. These IL operands hold tokens:

| Instructions | Token tables |
| --- | --- |
| `call`, `callvirt`, `newobj`, `jmp`, `ldftn`, `ldvirtftn` | MethodDef, MemberRef, MethodSpec |
| `ldfld`, `stfld`, `ldflda`, `ldsfld`, `stsfld`, `ldsflda` | Field, MemberRef |
| `ldstr` | #US offset (0x70) |
| `box`, `unbox`, `unbox.any`, `castclass`, `isinst`, `newarr`, `ldelema`, `ldelem`, `stelem`, `ldobj`, `stobj`, `cpobj`, `initobj`, `sizeof`, `mkrefany`, `refanyval`, `constrained.` | TypeDef, TypeRef, TypeSpec |
| `ldtoken` | any type, method or field token |
| `calli` | StandAloneSig |

Outside the IL stream, tokens also appear in:

* the fat method header's `LocalVarSigTok` (StandAloneSig);
* the `ClassToken` of a typed `catch` clause;
* the CLI header's `EntryPointToken`;
* the portable PDB (`#Pdb` EntryPoint, and import and local-constant
  blobs).

Coded indexes *inside tables* are not tokens. Each is its own packing of
(table, row). The meaning is the same, the encoding is different.

---

## 2.8 Ownership Lists: How A Type Owns Its Methods

No column in MethodDef says "I belong to type X". Instead, TypeDef says
"my methods start at row M". A type owns MethodDef rows from its own
`MethodList` up to, but not including, the next TypeDef's `MethodList`. The
last type owns rows up to the end of the table (II.22.37). The same
scheme links:

| Owner table | Column | Owned table |
| --- | --- | --- |
| TypeDef | FieldList | Field |
| TypeDef | MethodList | MethodDef |
| MethodDef | ParamList | Param |
| EventMap | EventList | Event |
| PropertyMap | PropertyList | Property |

RichCs, measured (MethodDef has 20 rows):

```text
TypeDef row  name                            MethodList   owns MethodDef rows
  1          <Module>                          1          [1, 1)   (none)
  2          IShape                            1          [1, 2)   Area*
  3          Base                              2          [2, 4)   get_Kind*, .ctor
  4          Circle                            4          [4, 15)  .ctor Area get_Kind add_Changed
                                                                   remove_Changed Touch Identity
                                                                   UseGeneric Safe Ptr .cctor
  5          <PrivateImplementationDetails>   15          [15,15)  (none)
  6          Nested                           15          [15,17)  Hello .ctor
  7          Op                               17          [17,21)  .ctor Invoke* BeginInvoke* EndInvoke*
  8          __StaticArrayInitTypeSize=32     21          [21,21)  (none: 21 = row count + 1)
                                                        (* = RVA 0: abstract or runtime-implemented)
```

Two facts jump out:

1. **An empty run points at the next run's start**, and the last type's
   empty run points *one past the end* (21 = 20 + 1). An index equal to
   row count + 1 is legal in an owner column, but nowhere else.
2. **Methods must be stored grouped by type**, in TypeDef order. You
   cannot add a method to `Circle` by appending a MethodDef row at the
   end. It would belong to `__StaticArrayInitTypeSize=32`.

The same holds one level down. MethodDef.ParamList for RichCs is 1, 1, 1,
1, 2, 2, 2, 3, 4, 4, 5, 5, 6, 7, 7, 7, 7, 9, 10, 13, with Param having 13
rows. So `BeginInvoke` (row 19) owns Param [10, 13): `a`, `callback`,
`object`. Param rows exist only for parameters that have a name, flags or
default value. `Sequence` 0 is the return value.

### Why inserting in the middle hurts

Suppose a rewriter adds a helper method *to `Circle`*. It must go at
MethodDef row 15. Rows 15–20 become 16–21. Then every reference to them
must change:

| Where MethodDef row numbers live | Must be rewritten |
| --- | --- |
| TypeDef.MethodList of `<PID>`, `Nested`, `Op`, `__Static…` | 15 → 16, 17 → 18, 21 → 22 |
| IL `call`/`newobj`/`ldftn` operands anywhere in the module | e.g. a call to `Nested::Hello` `0x0600000F` → `0x06000010` |
| MethodSemantics.Method, MethodImpl (MethodDefOrRef) | yes |
| GenericParam.Owner, MethodSpec.Method (`Identity` is row 10: unaffected here, but not in general) | yes |
| CustomAttribute.Parent (HasCustomAttribute tag 0), CustomAttribute.Type (tag 2, for attributes whose constructor is defined in this module), DeclSecurity.Parent, ImplMap.MemberForwarded, MemberRef.Class (tag 3) | yes |
| CLI `EntryPointToken` | yes |
| Portable PDB: MethodDebugInformation (one row per MethodDef, *implicitly* aligned!), LocalScope.Method, StateMachineMethod, CustomDebugInformation.Parent | yes |

TypeDef insertions are worse still. TypeDef row numbers also live inside
**signature blobs** (§2.6), TypeSpec and MethodSpec blobs, `catch` clause
tokens, NestedClass, InterfaceImpl, ClassLayout, Event/PropertyMap
parents, and more. Moving one TypeDef can touch every blob in the module.

> **Analogy.** Ownership runs are like seat numbers in a theatre where each
> row only records "my first seat". Adding a seat in row C renumbers
> every seat behind it, and every ticket already sold for those seats.
> Adding a new row at the back of the theatre renumbers nothing.

---

## 2.9 Sorted Tables

ECMA II.22 requires these tables to be sorted by a key column. SRM's
`MetadataBuilder.ValidateOrder` repeats the list:

| Table | Key | Referenced by other rows? |
| --- | --- | --- |
| ClassLayout | Parent | no |
| Constant | Parent | no |
| CustomAttribute | Parent | **no** (so it can be freely re-sorted) |
| DeclSecurity | Parent | yes in principle (HasCustomAttribute tag 8). SRM auto-sorts it anyway, on the assumption that nothing attaches attributes to permission sets. |
| FieldLayout | Field | no |
| FieldMarshal | Parent | no |
| FieldRVA | Field | no |
| GenericParam | Owner, then Number | **yes** (GenericParamConstraint, HasCustomAttribute) |
| GenericParamConstraint | Owner | yes (HasCustomAttribute) |
| ImplMap | MemberForwarded | no |
| InterfaceImpl | Class | **yes** (HasCustomAttribute tag 5) |
| MethodImpl | Class | no |
| MethodSemantics | Association | no |
| NestedClass | NestedClass | no |

The "key" is the raw column value. For a coded index that is the coded
number (`row << tag_bits | tag`), so rows from different parent tables
**interleave** by row number. Also, TypeDef (and, per the Augments,
ExportedType) must list an enclosing type before its nested types.

What readers do with the `Sorted` bit, from SRM `Internal/Tables.cs`:

* `InterfaceImplTableReader`: if the bit is clear *and* the rows are not
  sorted, it throws `TableNotSorted`.
* `CustomAttributeTableReader`: if the bit is clear and the rows are
  unsorted, it quietly builds a sorted index (`PtrTable`) and carries on.
* In both, `if (!declaredSorted && !CheckSorted())`. **If the bit says
  "sorted", the reader believes it and binary-searches.** A rewriter that
  appends a CustomAttribute row out of order, and leaves the bit set, gets
  *no error*. It gets attributes that quietly go missing from lookups.

Rule for writers: after adding rows, **sort the tables whose rows nothing
refers to**. For referenced tables (GenericParam, InterfaceImpl,
DeclSecurity, GenericParamConstraint), *append in already-sorted order*.
Otherwise you must remap every reference to the rows you moved.

---

## 2.10 What Else Lives At The Edges: The PDB's View Of The Tables

The portable PDB is a second metadata blob (`BSJB`, version `PDB v1.0`).
It is tied to the assembly by row numbers. Its `#Pdb` stream
(`PortablePdb-Metadata.md`) holds:

| Offset | Size | Field | TinyCs.pdb |
| --- | --- | --- | --- |
| 0 | 20 | PDB id | `04ff6393…6a8a` + `a6028fb3` (= CodeView GUID + stamp, §1.12) |
| 20 | 4 | EntryPoint | 0 |
| 24 | 8 | ReferencedTypeSystemTables | the assembly's `Valid` mask |
| 32 | 4·n | TypeSystemTableRows | Module 1, TypeRef 13, TypeDef 2, Field 1, MethodDef 3, Param 1, MemberRef 12, CustomAttribute 11, Assembly 1, AssemblyRef 1 |

Index widths inside the PDB's own tables (for example
`LocalScope.Method`) are computed from **those** row counts. And
"MethodDebugInformation table is either empty (missing) or has exactly as
many rows as MethodDef table". So adding even one MethodDef to the DLL
means:

* updating `TypeSystemTableRows`;
* adding a MethodDebugInformation row (Document 0, SequencePoints 0 for a
  synthetic method);
* producing a new PDB ID and checksum (§1.13).

---

## 2.11 Adding The Probe-Hit Storage: Three Designs

A probe is a few IL instructions at a point of interest. For example:
"set `hits[17] = 1`" or "call `Hit(17)`". The instructions need somewhere
to write: an `int[]` (or `bool[]`) allocated once per module. Here are
three ways to give the IL a token for that storage. Each is measured
against TinyCs.

### Design A: append a new type to this module

Add everything *after* the last existing row of each table:

```text
#Strings  + "<Coverage>Hits" (type) , "Hits" (field) , "Hit" (method)   appended at 0x200...
#Blob     + 06 1D 08          (field sig: int32[])
          + 00 01 01 08       (method sig: static void (int32))
          + 00 00 01          (static void () for .cctor)
TypeDef   row 3: Flags NotPublic|Abstract|Sealed (no BeforeFieldInit), Extends TypeRef 13 (Object),
                 FieldList = 2 (old Field count + 1), MethodList = 4 (old MethodDef count + 1)
Field     row 2: Assembly|Static|InitOnly "Hits", sig 06 1D 08
MethodDef row 4: "Hit" (static), ParamList = 2;  row 5: ".cctor" allocating the array, ParamList = 2
```

**Why this shifts nothing.** The old last type (`Counter`) owned
MethodDefs [1, end) and Fields [1, end). The new TypeDef's `MethodList`
= 4 and `FieldList` = 2 now close `Counter`'s runs at exactly the rows it
already owned. Every existing RID, token, signature and PDB row is
unchanged. Heap offsets are stable too, because we only appended. That
includes `ldstr` tokens.

**What still changes:**

* row counts. Re-check every width rule from §2.3. If any width grows,
  re-serialize all of `#~`. The *numbers* stay the same; only the byte
  widths change.
* MethodDef RVAs of instrumented bodies;
* sorted tables, if you add attribute rows. A `[CompilerGenerated]` on
  TypeDef 3 has Parent coded value 3 << 5 | 3 = 0x63, which sorts *after*
  the Assembly rows (0x2E) in TinyCs. In a bigger module it would land in
  the middle, so you sort.
* the PDB (§2.10);
* the MVID and the rest of §1.13.

**Pros.** Self-contained: no deployment changes. Probes use
`ldsfld`/`stelem`, which is the fastest form. Existing tokens are
untouched. This is what Coverlet does: its `coverlet.core.dll` 6.0.2
contains `ModuleTrackerTemplate` and `AddCustomModuleTrackerToModule`.
It clones a tracker type into each instrumented module.

**Cons.**

* Every module needs its own flush/registration logic (process-exit
  hooks, a file path to write to), cloned as IL.
* Adding a type named by the tool to the user's assembly is visible to
  reflection.
* A **module initializer** (`<Module>.cctor`) would be tempting for
  registration. But `<Module>` is TypeDef row 1, so adding a method to it
  inserts a MethodDef row at the *front*. That is the expensive case from
  §2.8. Use the new type's own `.cctor` (with `BeforeFieldInit` cleared,
  so it runs at a predictable time).

### Design B: call a separate helper assembly

Touch only *reference* tables, which have no ownership runs:

```text
AssemblyRef row 2: "Coverage.Runtime" 1.0.0.0 (PublicKeyOrToken if the helper is signed)
TypeRef     row 14: ResolutionScope = AssemblyRef 2 -> coded (2 << 2) | 2 = 0x0A,
                    "Tracker" in "Coverage"
MemberRef   row 13: Class = TypeRef 14 -> coded (14 << 3) | 1 = 0x71,
                    "Hit", sig 00 02 01 08 08   (static void (int32 module, int32 probe))
probe IL:   ldc.i4 <moduleId>; ldc.i4 <probeId>; call 0x0A00000D
```

**Why this shifts nothing.** AssemblyRef, TypeRef and MemberRef rows are
referenced only by later rows and by IL. Appending makes new RIDs and
moves no old ones. TypeDef, MethodDef and Field do not change at all.
The PDB's MethodDebugInformation keeps its row count. Only
`TypeSystemTableRows` changes.

**Pros.** The smallest metadata change. All the clever runtime code (hit
storage, thread safety, flushing) lives in one ordinary, tested C#
assembly.

**Cons.**

* **Deployment.** The helper DLL must be loadable by the instrumented
  program. In .NET, an application with a `.deps.json` only gets the
  assemblies it lists on its trusted-platform list. A new AssemblyRef
  that is not listed may fail to resolve. Then the instrumented program
  crashes with `FileNotFoundException` on its first probe. You must edit
  `deps.json`, or hook `AssemblyLoadContext.Resolving`, or ship the
  helper beside the app.
* **Probe cost.** Every probe is a cross-assembly static call. The JIT
  can inline a small one, but not reliably.
* **Version skew.** Identity must match exactly, including the public key
  token if the helper is strong-named.
* **Recursion.** Instrumenting the helper itself is forbidden.

### Design C: re-emit everything with a writer

Read the whole module into an object model, add the type and method there,
and write a brand-new file with a metadata *writer*. Mono.Cecil and dnlib
work this way, and so does SRM's `MetadataBuilder`.

**Pros.**

* Widths, heap layout, sorting, ownership runs, RVAs, and the PE layout
  are all computed in one place, from scratch.
* You can put the new method anywhere: inside the instrumented type, or
  in `<Module>`. The writer renumbers everything consistently.

**Cons.**

* You must model **everything** that holds a row number or heap offset,
  or the renumbering corrupts it: every table, every signature kind (with
  its TypeDefOrRefOrSpecEncoded), TypeSpec and MethodSpec blobs, method
  headers, EH clauses, `ldstr` offsets (the `#US` heap is rebuilt, so all
  `0x70……` tokens change), and the PDB.
* Anything the model does not know is silently dropped. Examples: the
  `HeapSizes` 0x40 extra data, a `#JTD` stream, a vendor heap, unused
  heap entries that someone refers to by offset, the exact order of
  `#Strings`.
* The output is no longer "the input plus a delta". Untouched parts
  change bytes, which makes diffs and reproducibility harder.

### Trade-offs at a glance

| | A: append type here | B: helper assembly | C: full re-emit |
| --- | --- | --- | --- |
| Existing RIDs / tokens change | no | no | **yes** (unless the writer preserves order) |
| Existing heap offsets change | no | no | usually yes |
| Signature blobs rewritten | no | no | yes, if TypeDef/TypeRef/TypeSpec RIDs change |
| `#~` re-serialized | yes | yes | yes |
| Deployment changes | none | helper DLL + resolution | none |
| PDB edits | row counts + MethodDebugInformation rows | row counts only | full rewrite |
| Probe speed | fastest (`ldsfld`/`stelem`) | static call | either |
| Risk of losing unknown data | low | low | **highest** |
| Implementation size | medium | small | large |

A good first design combines A's **token stability** with C's
**serializer**:

* parse everything;
* *append* new rows and heap entries only;
* keep existing RIDs and heap offsets;
* then serialize `#~` and the heaps afresh with correct widths, sorting
  and alignment.

Every existing token in every IL body, blob and PDB stays valid by
construction. The only thing that moves is method bodies, through their
RVAs.

---

## 2.12 A Reference Design To Learn From: SRM's `MetadataBuilder`

`System.Reflection.Metadata.Ecma335.MetadataBuilder` (files
`MetadataBuilder.Tables.cs`, `MetadataBuilder.Heaps.cs`,
`MetadataSizes.cs`, `MetadataRootBuilder.cs`; the PE layer is
`PortableExecutable/ManagedPEBuilder.cs`) is what Roslyn uses. We will
not depend on it, but its shape answers many design questions.

1. **Rows are appended. A row's RID is the order of addition.**
   `AddTypeDefinition(attributes, @namespace, name, baseType, fieldList,
   methodList)` makes the *caller* pass the first field and method handle.
   The doc comment explains the empty-run rule from §2.8: "If the type
   declares methods the handle of the first one, otherwise the handle of
   the first method declared by the next type definition." The builder
   does not reorder TypeDefs, Fields or MethodDefs, because things refer
   to them.
2. **Tables nobody refers to are auto-sorted. Referenced tables are only
   validated.** The comment in `ValidateOrder` lists every sorted table and
   says "Auto-ordered: Yes" for Constant, CustomAttribute, DeclSecurity,
   FieldMarshal, MethodSemantics and CustomDebugInformation. For
   GenericParam, InterfaceImpl and others, it says "We can't easily
   automatically order these since they represent entities that can be
   referenced by other tables/blobs … would require updating all
   references", and throws if they are out of order. That is the same rule
   as §2.9.
3. **Widths are decided last.** `MetadataSizes` is computed from the final
   row counts and heap sizes (`IsReferenceSmall(tagBitSize, tables…)`;
   heaps small if ≤ 0xFFFF). Nothing is written until every row exists. A
   rewriter should do the same: never patch widths in place.
4. **Heap entries are de-duplicated handles.** `GetOrAddString`,
   `GetOrAddBlob`, `GetOrAddUserString` and `GetOrAddGuid` return
   existing handles for equal content. A `StringHandle` is *virtual*
   until serialization, when `SerializeStringHeap` sorts by suffix and
   folds suffixes (§2.6). The constructor also accepts heap *start
   offsets* (`userStringHeapStartOffset`, `stringHeapStartOffset`, …).
   That is how EnC deltas continue an existing heap: an append-only model
   built into the API.
5. **Addresses are bound late.** `AddMethodDefinition(…, bodyOffset, …)`
   takes an offset into the IL stream. `SerializeMethodDefTable` writes
   `methodBodyStreamRva + method.BodyOffset` only once `ManagedPEBuilder`
   knows where `.text` starts. The MVID and user strings can also be
   *reserved* (`ReserveGuid`, `ReserveUserString`) and patched after
   hashing, which is how the deterministic MVID of §1.13 is written.
6. **The PE layer owns the layout.** `ManagedTextSection` fixes the order
   of `.text` and the alignments (IL bodies; mapped field data aligned to
   8). `PEBuilder.Serialize` writes headers, computes the content id via
   an `IdProvider`, patches the stamp, and (`Sign`) signs and checksums
   last.

What *not* to copy blindly: `MetadataBuilder` cannot read. It has no way
to "load this assembly and add one row". A rewriter needs a reader that
turns an existing module into builder calls in the *original* RID order.
That reader is where unknown tables, `#-` streams, extra data and
non-standard heaps must be detected and refused (or preserved), never
silently dropped.

---

## 2.13 What Goes Wrong If…

| Mistake | Symptom |
| --- | --- |
| A coded-index tag is read with the wrong bit count | references point at random rows; often a plausible-looking but wrong name |
| ResolutionScope tags 1 and 3 swapped | nested TypeRefs (`DebuggableAttribute+DebuggingModes`) resolve to a module, or crash |
| A new method is appended at the end of MethodDef while meant for an earlier type | it silently becomes a member of the *last* TypeDef |
| A row is inserted mid-table without remapping | `MissingMethodException`, `TypeLoadException`, or a *different* method being called |
| A sorted table is left unsorted with its `Sorted` bit set | binary search misses rows: custom attributes or nested types vanish, with no error |
| Widths are not recomputed after crossing 2,048 rows (HasCustomAttribute) | every following row is misaligned: total garbage |
| `#GUID` treated as 0-based | MVID reads as the following 16 bytes |
| User-string final byte omitted or wrong | the string still loads, but tools that trust the byte (and `ldstr` interning) disagree |
| PDB MethodDebugInformation not extended | debuggers map method *n*'s sequence points to the wrong method, or reject the PDB |
| The `#Pdb` TypeSystemTableRows stale | PDB table index widths are computed wrong: the PDB reads as garbage |
| Extra-data flag (HeapSizes 0x40) ignored | every table is 4 bytes off |

---

## 2.14 The Repository's `clr-pe-file`, Measured

`code/packages/python/clr-pe-file/src/clr_pe_file/pe_file.py`. Tested
against TinyCs, TinyFs, RichCs and six one-line probe libraries:

| Line(s) | Finding | Evidence |
| --- | --- | --- |
| 936–956 | **ResolutionScope tags wrong.** Tag 1 is treated as "nested TypeRef" (it is ModuleRef) and tag 3 returns the placeholder `"<typeref>"` (it is the enclosing TypeRef). | `DebuggingModes` in **every** sample reports scope `"<typeref>"`. |
| 805–835 | `_parse_method_signature` ignores the GENERIC flag (0x10), so it reads the generic-parameter count as the parameter count. | `public static int M<T>(T v)` decodes as `void M(int32)`, **silently wrong**. |
| 838–893 | `_parse_type_name` supports only primitives, CLASS/VALUETYPE, OBJECT, STRING and SZARRAY. I/U (0x18/0x19), BYREF, PTR, VAR, MVAR, GENERICINST, ARRAY, FNPTR, CMOD_*, TYPEDBYREF and PINNED raise. | `IntPtr` arg → `Unsupported … 0x18`; `ref int` → `0x10`; generic class → `0x13`; RichCs → `0x1e`. |
| 700 | MethodDef with RVA 0 crashes the whole decode. | interface-only and delegate-only libraries fail. |
| 653–655 | MemberRefs with a field signature (0x06) are dropped, so `resolve_member_reference` raises `KeyError` for valid tokens. | Code reading. |
| 391–402 | `_parse_table_layout` ignores HeapSizes 0x40 (extra data). It also does not check that `Valid` contains only known tables. | Code reading, against `MetadataReader.ReadMetadataTableHeader`. |
| 296, 1001–1110 | Accepts a `#-` stream, but `_table_row_size` has no sizes for FieldPtr/MethodPtr/ParamPtr/EventPtr/PropertyPtr (0x03/0x05/0x07/0x13/0x16), EncLog/EncMap (0x1E/0x1F) or 0x21/0x22/0x24/0x25. It raises `Unsupported metadata table`. It also ignores `#JTD` (all-4-byte indexes). | Code reading. |
| 761–786 | The method header reader ignores MoreSects (EH sections are never read). It does not check that fat headers are 4-byte aligned or have size 3. | RichCs `Safe` has 2 EH clauses; decoder reports none. |
| 1113–1120, 1136–1179 | Index width and coded-index tables: **correct**, and they match ECMA and SRM (including HasCustomAttribute's 22-entry order). | Cross-checked every row size against `MetadataReader.GetTableRowSize`. |

Verdict: good enough for its original job, which was running small
hand-picked programs. Not trustworthy as a coverage tool's front end. The
two silent misdecodes (ResolutionScope and generic signatures) are the
dangerous ones, because nothing crashes.

---

## Exercises

1. **Q.** A module has 70,000 strings-heap bytes, 3,000 MethodDefs, 500
   TypeDefs and 9,000 MemberRefs. How wide is each column of a
   CustomAttribute row?
   **A.** Parent is HasCustomAttribute (5 bits, limit 2,048). MethodDef
   (3,000) and MemberRef (9,000) both exceed it: **4 bytes**. Type is
   CustomAttributeType (3 bits, limit 8,192). MemberRef 9,000 > 8,191:
   **4 bytes**. Value is a blob index: 2 bytes, unless the blob heap is ≥
   64 KiB. The strings heap does not matter here. Row = 4 + 4 + 2 = 10
   bytes.

2. **Q.** Decode the MemberRefParent value 0x71.
   **A.** 0x71 = 0b111_0001. The tag is the low 3 bits = 1 → TypeRef.
   The row is 0x71 >> 3 = 14. So TypeRef 14.

3. **Q.** Why does TinyCs's TypeRef 4 have an empty namespace?
   **A.** It is a nested type (`DebuggingModes`). Its ResolutionScope is
   the enclosing TypeRef (tag 3), and nested type references carry their
   namespace on the outermost enclosing type only.

4. **Q.** `Greet` (MethodDef 2) has ParamList 2. Param has 1 row. Which
   Param rows does `Greet` own?
   **A.** [2, next method's ParamList = 2), which is none. `.ctor`
   (MethodDef 3, the last row) owns [2, Param count + 1 = 2), also none.

5. **Q.** Encode the user string `"don't"` in `#US`.
   **A.** Five UTF-16 code units = 10 bytes, plus the final byte = length
   11 → `0B`. The apostrophe is 0x27, which is in the special list, so the
   final byte is `01`. In full: `0B 64 00 6F 00 6E 00 27 00 74 00 01`.

6. **Q.** Which of these additions shift existing RIDs? (a) a new
   AssemblyRef; (b) a method added to `<Module>`; (c) a new last TypeDef
   with two fields; (d) a GenericParam for a new generic method appended
   at the end of MethodDef.
   **A.** (a) no. (b) yes: it is inserted at MethodDef row 1, the start
   of `<Module>`'s run. (c) no. (d) no RIDs shift, *if* the new
   GenericParam row's Owner sorts last. It does: the newest MethodDef has
   the highest row number, so the coded value `(rid << 1) | 1` is the
   largest. If an existing GenericParam has a TypeDef owner with a higher
   coded value, you must insert and remap.

7. **Q.** Why is re-sorting the CustomAttribute table safe but re-sorting
   InterfaceImpl is not?
   **A.** No column or blob refers to a CustomAttribute row. InterfaceImpl
   rows can be the *parent* of custom attributes (HasCustomAttribute tag
   5), so moving them requires remapping those Parent values.

8. **Q.** The `#GUID` heap of TinyCs is 16 bytes long. What does GUID
   index 2 mean?
   **A.** Bytes 16–31: out of range. That makes the file invalid. Index 0
   means "no GUID".

9. **Q.** In design B, why must the helper's MemberRef signature byte be
   `00`, not `20`?
   **A.** `Hit` is static. 0x20 (HASTHIS) would declare an instance method.
   The JIT would then expect a `this` argument, and binding would fail
   with `MissingMethodException`.

10. **Q.** A rewriter appends a CustomAttribute row with Parent 0x63 to a
    table whose last existing row has Parent 0x2E, and keeps the Sorted
    bit. Is the table still sorted?
    **A.** Yes, because 0x63 > 0x2E. Now append another with Parent 0x27
    (Module 1). It is no longer sorted, and readers that trust the bit
    may never find that attribute.

---

## Rewriter Checklist (Metadata Layer)

- [ ] Parse `#~` *and* `#-`, including `…Ptr` indirection and EnC
      tables, or refuse them explicitly. Honour HeapSizes 0x40 (extra
      data) and `#JTD`. Reject unknown `Valid` bits.
- [ ] Recompute **every** column width from final row counts and heap
      sizes (§2.3) before writing. Never patch rows in place.
- [ ] Use the exact coded-index tag tables (§2.3). ResolutionScope tag 3
      is TypeRef. CustomAttributeType uses tags 2 and 3 only.
- [ ] Add rows by **appending**. New types, with their fields and
      methods, go after the last TypeDef/Field/MethodDef. Never insert
      into an existing type's run (and therefore not into `<Module>`),
      unless a full remap is implemented and tested.
- [ ] Set the new TypeDef's FieldList and MethodList (and each new
      MethodDef's ParamList) to "old count + 1" when it owns nothing yet.
      Validate the run invariants (non-decreasing; ≤ count + 1).
- [ ] Append to heaps. Never move or deduplicate existing entries, so
      every existing `#Strings`/`#Blob`/`#GUID` index and `ldstr` token
      stays valid.
- [ ] After adding rows, sort the unreferenced sorted tables
      (CustomAttribute, Constant, FieldMarshal, MethodSemantics,
      ClassLayout, FieldLayout, FieldRVA, ImplMap, MethodImpl,
      NestedClass). For referenced ones (GenericParam,
      GenericParamConstraint, InterfaceImpl, DeclSecurity), append only
      in sorted order or remap. Keep the `Sorted` mask truthful.
- [ ] Keep enclosing TypeDefs before nested ones. Add NestedClass rows
      (sorted) for any nested helper type.
- [ ] Keep FieldRVA data bytes identical and aligned (Augments "Rules for
      IL Rewriters"), and update the RVAs.
- [ ] Remap tokens everywhere they live, if any RID changes: IL operands,
      `LocalVarSigTok`, EH `ClassToken`, `EntryPointToken`, signature
      blobs (TypeDefOrRefOrSpecEncoded), TypeSpec/MethodSpec blobs, and
      PDB tables and blobs.
- [ ] Update the PDB: `#Pdb` TypeSystemTableRows, one
      MethodDebugInformation row per MethodDef, and a new PDB ID and
      checksum (Chapter 1 checklist).
- [ ] Write a new MVID in the existing `#GUID` slot (Module row 1 keeps
      GUID index 1).
- [ ] Round-trip test: for an uninstrumented pass (zero probes), the
      output's tables, heaps and tokens must decode identically to the
      input's under an independent reader (SRM `MetadataReader`).
