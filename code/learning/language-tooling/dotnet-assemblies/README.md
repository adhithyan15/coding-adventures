# .NET Assemblies, From Bytes To Coverage

This track takes a .NET assembly apart, byte by byte, and puts it back
together with coverage probes in it. It exists because the repository is
going to build its own .NET coverage tool. The coverlet setup in our CI can
report 0% when the test host is killed before coverlet's exit-time flush has
written its data. Replacing a tool is only safe if we understand everything
it touches: the file format, the debug symbols, the IL, the compilers that
produce it, and the test processes that run it.

Every chapter works from **real files and real processes**. The DLLs and
PDBs were built with the .NET 9 SDK from small C# and F# samples. The process
traces come from `strace` and vstest's own diagnostic logs. Claims about
other tools cite their source code at a pinned revision. Where something
was only observed and not explained, the chapter says so.

## Chapters

1. [PE/COFF And The CLI Header](./01-pe-coff-and-the-cli-header.md) -
   the container: DOS stub, COFF and optional headers, sections and RVAs, the
   CLI header, the debug directory, and which numbers go stale when a method
   body changes.
2. [Metadata Tables, Heaps And Tokens](./02-metadata-tables-heaps-and-tokens.md) -
   the relational database inside every assembly: the `#~` stream, column
   widths, heaps, tokens, sorted tables, and where to put probe-hit storage.
3. [CIL Method Bodies, Branches And Exception Handlers](./03-cil-method-bodies-branches-and-exception-handlers.md) -
   method headers, opcode encoding, branch offsets, EH clauses, the
   verification rules, and probe insertion worked on real methods.
4. [Portable PDB And Sequence Points](./04-portable-pdb-and-sequence-points.md) -
   how "line 17" is defined: the PDB's identity link to the DLL, its tables,
   a sequence point blob decoded by hand, and what a rewriter must fix in it.
5. [How C# And F# Compile To IL](./05-how-csharp-and-fsharp-compile-to-il.md) -
   the scaffolding compilers invent (state machines, closures, tail calls,
   generated branches), and where probes and credit belong.
6. [Test Hosts And How Coverage Tools Work](./06-test-hosts-and-how-coverage-tools-work.md) -
   the vstest and Microsoft.Testing.Platform process models, coverlet end to
   end, its exit-time race on a millisecond timeline, and design lessons.
7. [Rewriting An Assembly Safely](./07-rewriting-an-assembly-safely.md) -
   a worked plan: read, model, modify, write; identity, signing, what to
   refuse, fuzzing, layered verification, capabilities and reuse.

## How To Read This

**In order, if you are new to .NET internals.** Each chapter builds on the
one before. Chapters 1 to 3 are the file format. Chapter 4 adds the debug
symbols. Chapter 5 adds the compilers. Chapter 6 adds the runtime processes.
Chapter 7 brings them together.

**By question, if you already know the basics:**

| If you want to know... | Read |
| --- | --- |
| why CI sometimes reports 0% coverage | chapter 6, sections 6.2, 6.4 and 6.5 |
| what our tool must do differently | chapter 6, section 6.7, and chapter 7 |
| what "line covered" actually means | chapter 4, section 4.5, then chapter 5 |
| how to insert a probe without breaking a method | chapter 3, then chapter 7, section 7.2 |
| how a DLL and its PDB stay paired | chapter 1, section 1.13, and chapter 4, sections 4.1 and 4.8 |
| whether to reuse the repository's Python CLR packages | chapter 2, section 2.14; chapter 3, section 9; chapter 7, section 7.10 |

**With a terminal open.** The chapters show the commands and small tools
behind every dump. Rebuild a sample, run the tool, and compare your bytes
with the chapter's. Deterministic builds make this practical: the same
source and SDK give the same bytes. Where your bytes differ, find out why.
That is the fastest way to learn which fields are content and which are
identity.

**Do the exercises.** Each chapter ends with exercises (answers included)
and a checklist. The checklists, taken together, are the raw material for
the coverage tool's specification. This track is learning material. It
explains and gives evidence; the spec decides.

## Conventions

- Hex bytes are shown as they appear in the file, lowest address first.
  Multi-byte integers are little-endian unless a chapter says otherwise.
- IL offsets are written `IL_001B`; tokens are written `0x06000001`.
- "SRM" means `System.Reflection.Metadata`, the runtime's own metadata
  reader and writer, which both Roslyn and the F# compiler use.
- "What goes wrong if..." sections describe failures we reproduced or that
  follow directly from the cited source. Speculation is labelled as such.

## Related

- [WebAssembly from bytes to execution](../webassembly-from-bytes-to-execution.md)
  is a shorter walk through another binary format with the same approach.
- The repository's Python packages `clr-pe-file`,
  `clr-bytecode-disassembler`, `cil-bytecode-builder` and
  `cli-assembly-writer` are measured against real assemblies in chapters 2,
  3 and 7.
