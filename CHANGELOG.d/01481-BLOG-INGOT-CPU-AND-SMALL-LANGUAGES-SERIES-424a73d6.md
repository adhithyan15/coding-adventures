### Add four blog posts on the Ingot CPU family and the small-language ladder

- Added four posts to `code/sites/blog/data/`, dated 2026-12-18 to 2026-12-21:
  - "From NAND to Nib on our own 4-bit CPU" (PF00 post B16): the Ingot-4 survey, the four Nib miscompilations fixed first, the six blocks, HNLF, the ROM-fed top level, three-way lock-step with mutation sweeps, and the SAT/DRAT block proofs with sabotage controls; what is not done (Verilog writer, whole-chip refinement, Tiny Tapeout);
  - "Building a CPU the way we build software": how the method differs from an RTL-and-synthesis flow, the ING00 kit and quality gates, the claim ladder, capability-free bounded tools, Rust-only, and the history-led rung table, with its costs;
  - "Small languages as historical snapshots": Nib, Oct, MacroNib/MacroOct and the historical-language frontends;
  - "How far are we from C?": a 28-snippet probe of `c-parser` (three parse as intended), the partial PREP01 C dialect, and the grammar, `typedef`, type-system, IR-route, C-library and hardware gaps.
- Each post carries the AI-authorship note; claims cite files, pull requests or commands, checked against `origin/main` at `9a64a98004`.
- Registered the posts and their identity sidecars in the TypeScript blog exact-input rule and the `source-collection/typescript-blog-exact-inputs` case; regenerated the Go, Haskell, Swift, C#, Elixir and Lua embeds and every digest pin with `sync-boundary`.
