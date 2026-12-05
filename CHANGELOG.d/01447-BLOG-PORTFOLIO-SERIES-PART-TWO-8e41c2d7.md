### Add nine more portfolio blog posts (B9–B15, B17, and an adopted article)

- Added "Agent engineering from first principles" (2026-11-30), adopted from #20577, rewritten in the series voice with the AI-authorship note and fact-checked; its dead link to a dropped spec became primary sources.
- Added eight posts to `code/sites/blog/data/`, dated 2026-12-10 to 2026-12-17:
  - evidence that computes itself (Warrant);
  - a proof checker small enough to trust (`lean-kernel`/`pif-check`);
  - eight backends, one answer (the execution matrix);
  - grammar files as Lego bricks;
  - one UI language, nine hosts (Mosaic);
  - the LLM decomposes, the engine decides (Adjudication, research);
  - a post-mortem of a twelve-day loop stall;
  - a spec test suite beating nearly 500 unit tests (WebAssembly).
- Each post carries the owner-approved AI-authorship note. Every factual claim cites a pull request, a commit, a file or a command. Independent fact-checks corrected the drafts against the repository before commit; they keep the negative results and the unfinished parts.
- Registered the posts and their persisted-identity sidecars in the TypeScript blog exact-input rule. Regenerated the registry projections, the generated embeds (Go, Haskell, Swift, C#, Elixir) and every digest pin with `sync-boundary`. This is the last post batch registered file by file: package-declared inputs are tracked as Kiln work.
