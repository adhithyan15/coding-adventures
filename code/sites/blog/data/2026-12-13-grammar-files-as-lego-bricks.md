---
title: Grammar files as Lego bricks
date: 2026-12-13
excerpt: A lexer and a parser are data in this repository, not code. What that bought us across languages, what it cost, and which of the "languages built from bricks" really are.
---

# Grammar files as Lego bricks

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

"Lego" is only an analogy here: a small set of standard pieces (a token file, a grammar file, an engine that reads both) that snap together into things nobody designed the pieces for. This post tests how far that holds. The short version: the grammar files really are shared, the engines that read them are not, and one of the products often grouped under this idea uses a different mechanism.

## The idea, and the count

A grammar-driven front end in this repository is two text files. A `.tokens` file lists the lexical rules (token names and patterns, skip rules, keywords). A `.grammar` file lists the syntax rules in an EBNF-like notation. A generic lexer and a generic parser read both, so a new language needs no new lexer or parser engine, only data and thin wrapper packages.

As of `aa4440111d` on main, `code/grammars` contains:

```sh
git ls-tree -r --name-only origin/main code/grammars | grep -c '\.tokens$'   # 309
git ls-tree -r --name-only origin/main code/grammars | grep -c '\.grammar$'  # 306
```

Those files sit in 63 top-level directories. The count overstates the number of distinct languages: one directory (`perl`) holds 238 of them across release versions, and C#, Java, F#, Python, ECMAScript and Haskell are each stored as a family of versioned pairs. The same two file formats describe JSON, CSS, TOML, XML, SQL, ALGOL 60, Prolog, Mermaid (34 `.grammar` files under `code/grammars/mermaid`), and a `strace` line format used by Kiln's tracer.

The engine side is where the analogy bends. `lexer`, `parser` and `grammar-tools` each exist as a package in the same 15 language directories under `code/packages`. That is 15 implementations of the engine, not one engine called from 15 places. PR #42 shows what that cost on day one: its Elixir part says "infrastructure built from scratch" and ported the grammar-tools, lexer and parser packages in the same pull request as the JSON grammar. What is written once is the grammar, and what is re-implemented per lane is everything that reads it.

## Each grammar forced an engine feature

JSON was the first one (PR #42, merged 2026-03-20). Its description lists 11 token types and 4 grammar rules, and one infrastructure fix: the lexer's escape handling needed `\b`, `\f`, `\r`, `\/` and `\uXXXX`.

CSS3 was deliberately an "infrastructure stress test" (PR #49, same day). It added two directives to the token format: `escapes: none`, because CSS escapes differ from JSON's, and an `errors:` section of fallback patterns such as `BAD_STRING`. It also added a command-line grammar validator. The CSS grammar was 40 token definitions and 36 rules.

XML needed the lexer to change mode in the middle of a file: inside a tag, a comment and a CDATA section the same characters mean different things. PR #112 (merged 2026-03-22) added `group NAME:` sections to `.tokens` files, a stack of active groups, and an on-token callback that can push and pop groups. Its description says it was implemented in six languages (Python, Ruby, TypeScript, Go, Rust, Elixir). As of `aa4440111d`, 28 `.tokens` files contain a `group` section.

The same pattern repeats, each time with a feature rather than a special case:

- **Indentation as syntax** (`mode: indentation`) for Python-style input. 19 `.tokens` files use it, and Kiln's embedded BUILD grammar uses the same mode (next section).
- **Soft keywords**, words that are keywords only in some positions, were added with versioned Python lexers in PR #545. 6 `.tokens` files carry the section.
- **Layout (offside rule) lexing** for Haskell. PR #770 started it as a prototype in the Ruby stack only; PR #780 ported it to the shared lexer stacks. 7 `.tokens` files declare `mode: layout`.

(Counts: `git grep -l -E '<pattern>' origin/main -- 'code/grammars/*.tokens' | wc -l`.)

Each feature hardens the engine, and each must then behave identically in 15 lanes, which is the cost we turn to below.

## What was built from the bricks

**Lattice**, a CSS superset (variables, mixins, `@if`/`@for`/`@each`, functions, modules), is two data files, `code/grammars/lattice/lattice.tokens` (204 lines) and `lattice.grammar` (447 lines), plus a transformer and an emitter per language. The first version was PR #169 (merged 2026-03-23, "4 packages, 372 tests"). As of `aa4440111d`, `lattice-lexer` and `lattice-parser` exist in 14 language lanes (plus WebAssembly bindings of the Rust one), but `lattice-transpiler` (the part that turns the syntax tree into CSS) exists in only 8 (elixir, go, lua, perl, python, ruby, rust, typescript). The grammar spreads cheaply; the semantics have to be written per language. Its documentation site and playground, `code/programs/typescript/lattice-docs`, has a GitHub Pages deploy workflow; we have not re-checked the deployment.

The best evidence of usability came from use. PR #303 (merged 2026-03-25) fixed five bugs found by compiling the stylesheet of one of our own applications, Engram. Where they landed is instructive: two were grammar bugs (a map literal could not appear in a variable declaration, and a named mixin argument such as `@include btn($gap: 2px)` was silently parsed as an unknown at-rule because a colon was not valid in that position), and one was a stack overflow in the evaluator when a mixin parameter shared a name with a caller's variable. The other two were in value conversion and function-argument spacing. The grammar was the right place to fix some of the failures and the wrong place for others. The PR added 26 tests and reports 117 passing.

**Mermaid** (PR #10137, merged 2026-08-09, "Build the grammar-first Mermaid compatibility pipeline") is a family of 34 `.grammar` files, one per diagram type, most with corpora from a pinned Mermaid version (`11.16.1` in the file names).

**Kiln's BUILD syntax** is the case where our own framing needs a correction. Kiln has no `.tokens`/`.grammar` pair under `code/grammars`. Its native planner, `code/programs/go/kiln/nativeplan.go`, holds a small token string (`mode: indentation`) and grammar string as Go constants, and its comment says "Kiln owns no tokenizer or parser": they are passed to the shared `grammar-tools`, `lexer` and `parser` Go packages. So the framing holds in spirit (no hand-written parser), but the grammar is embedded in the program, is a "small, closed BUILD profile", and is not one of the 309 files. The full language, KILN01, is still a draft. An earlier post in this series covers Kiln's actual status.

**CLI Builder** belongs in a different drawer. PR #59 (spec, merged 2026-03-21) describes "declarative CLI parsing via directed graph + state machine": a JSON file states a tool's flags and subcommands, and a runtime library parses `argv` against it. It does not use the token and grammar files. It rhymes with them (the shape lives in data, the engine is generic) and `cli-builder` exists in the same 15 language directories, but it is a second mechanism. The two meet at least once: PR #345 moved the grammar-tools command line out of the library packages into per-language programs driven by one shared spec, `code/specs/grammar-tools.json`. The tool that validates grammars is itself described by a CLI Builder file.

## Costs

**Startup and deployment: compile the grammar.** Originally every lexer and parser found `code/grammars` by walking up the directory tree and re-parsed the file on each run. `code/specs/compiled-grammars.md` lists the three costs: file I/O at startup, parse overhead, and coupling the program to the repository layout. The answer, a four-PR series, was to compile each grammar into a checked-in, language-native `_grammar.<ext>` file. Its third step, PR #356 (merged 2026-03-27), generated 127 such files; as of `aa4440111d` there are 311 files named `_grammar.<ext>` (`git ls-tree -r --name-only origin/main code | grep -c -E '(^|/)_grammar\.[a-z]+$'`). That list does not cover every embedded form: the Swift lane keeps its own copies.

**Drift.** A checked-in projection of a shared source can go stale, and CI only catches it in the lane it selects. Three lessons record this:

- `a-shared-grammar-edit-must-regenerate-every-checked-in-language-projection-selec`: after editing `code/grammars/toml/toml.tokens`, only the TypeScript copy was regenerated, and Ruby's `_grammar.rb` was stale.
- `a-shared-tokens-edit-must-regenerate-the-swift-embedded-grammars-too-and`: two earlier PRs (#17722, #17901) edited shared `.tokens` files and merged green because they never built a Swift package. Later PRs that did build one failed, and eleven Swift lexer and parser packages were skipped as a result.
- `a-huge-diff-from-regenerating-a-committed-grammar-rs-may-be-only`: a regeneration produced a 65,302-line diff that was first written up as generator drift and steered a plan. It was only `rustfmt`; formatting the output reproduced the committed file byte for byte.

**The engine's own surprises.** One lesson shows why a spec for a token file is a claim about the engine, not a fact: a grammar with no `skip` section still has the lexer skip spaces, tabs and carriage returns, so a whitespace-exact format must declare a skip pattern that can never match (`a-grammar-with-no-skip-section-still-has-the-grammarlexer-silently-skip`, applied in `code/grammars/pif/pif.tokens`).

**Recursion depth.** A generic recursive-descent parser fed hostile nesting needs a depth limit, and the limit has to be reported honestly. The lesson `a-grammarparser-depth-refusal-that-an-optional-or-repetition-backtracks-past-sur` records that when the refusal happened inside an optional or a repetition, the enclosing rule backtracked, succeeded on less input, and the user saw an ordinary "expected NEWLINE" error instead of the depth-limit message. It is marked superseded: `parse()` now always returns the dedicated message. The limit itself remains, so deeply nested input is refused, not parsed.

**Speed.** Kiln's tracer lexes `strace` output with the shared Go lexer and the `strace` grammar. PR #19537 (merged 2026-11-17) compiled the lexer's patterns and added byte-loop matchers, and reports strace-like input going from 0.23 to about 39–46 MB/s per line on one Apple M2 Max core. `code/programs/go/kiln/ci/G1_PROFILE_RECEIPT.md` records a 66,600-byte synthetic slice at 13.2 MB/s against a 14 MB/s gate on one runner type, with `GrammarLexer.applyTransitions` at 10.22 to 12.15 percent of flat CPU samples. PR #19657 (merged 2026-11-18) walks the transition table by index; the receipt reports that function falling from 13.79–15.17 percent to 1.47–1.84 percent on one host type, and elapsed time 2.09 to 8.55 percent lower across four. Its protected CI run still failed, at 13.7 MB/s. Meanwhile PR #19633 found the fixed floor was measuring host speed (12.3 to 21.6 MB/s across runners) and restated it as a raw 8 MB/s floor plus a host-normalised 14 MB/s, and #19657's description reports its jobs passing under that gate. The receipt calls its own numbers bounded evidence for those runners.

## What we would claim

The grammar files, the validator and the compiled projections are checked by tests in the lanes CI selects, and the pieces really do compose. We would not claim the engines are equivalent across 15 languages. The closest check is small: `code/specs/fixtures/language-frontends-v1` holds one expected token stream and syntax tree for each of 12 grammar families, produced by the Python engine and replayed by 16 Dart lexer and parser tests and one Swift test. Its README says these simple cases do not establish parity for indentation, preprocessing and other contextual features. We also would not claim that Lattice or Kiln are "just grammars": the evaluator, the emitter and the build planner are ordinary code per language. The bricks are real, but they are the cheap part.

## Check it yourself

```sh
git ls-tree -r --name-only origin/main code/grammars | grep -c '\.tokens$'
git ls-tree -r --name-only origin/main code/grammars | grep -c '\.grammar$'
git show origin/main:code/specs/compiled-grammars.md | head -20
git show origin/main:code/programs/go/kiln/nativeplan.go | sed -n 20,50p
```
