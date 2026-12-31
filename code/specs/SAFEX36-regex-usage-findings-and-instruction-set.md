# SAFEX36: what regexes are used for, and a small instruction set for SafeX

> **Status: exploratory and preliminary. Calibration sample only.**
>
> - The "job" and "purpose" labels in this note come from the fixed rules of a
>   **deterministic decoder** (the rules were written with AI help), plus **two
>   blind AI coders** for two judgement calls (`TOK`, a token of a tokenizer,
>   and `UNK`, unknown). **No person has validated any of it.**
> - The rules that produce the labels were revised using the very records the
>   figures come from. The error on new records will be higher.
> - **This is not a confirmatory result.** Intervals describe these samples
>   only.
> - The instruction set is a proposal. Nothing here says it is implemented,
>   safe, fast or verified.

This is a research note. It records what a study of real-world regular
expressions found, and the small instruction set it suggests for SafeX.

SafeX is a pattern language that aims to be readable and free of footguns
([SAFEX20](SAFEX20-readable-pattern-language.md)). A **footgun** here is a
regex feature that is easy to use wrongly or can make matching very slow. We
look at three families: lazy quantifiers, backreferences and lookarounds.

This note does not change any other spec. Where it disagrees with one, section
9 says so, and the other spec stays in force until it is amended.

## 1. The questions

1. What **job** is a regex usually doing?
2. When someone uses a footgun, **what did they want**?
3. Which small set of **instructions** can state those jobs without the
   footguns?
4. How would an engine **plan** their execution?

The paper protocol is [SAFEX29](SAFEX29-paper-evidence-and-corpus-study.md).
This note is an earlier, exploratory look. It is not a run of that protocol.

## 2. Method, in brief

### 2.1 Where the patterns come from

Regex corpora from published research overlap, so they were consolidated and
de-duplicated. At least one source is not yet publicly released. The
first consolidated build held about 2.1 million distinct pattern texts. Records
were then screened for privacy and some were withheld.

The samples are drawn from five **frames** (a frame is a list you sample from).

| Frame | What it is | Patterns in frame |
|---|---|---|
| npm (2018) | Patterns extracted from JavaScript packages | 349,851 |
| PyPI (2018) | Patterns extracted from Python packages | 63,351 |
| Lingua Franca | Patterns from modules in several languages | 537,803 |
| RegExLib | A public library where people post validators (via RegexCompBench) | 3,586 |
| RegexReuseDB | Open-source code, only patterns written as literals in source | 302,177 |

Only aggregate figures appear here. No records are published with this note,
and no pattern text from any corpus is quoted. **Every example in this note was
invented for it.**

#### Sources and credit

| Corpus | Authors and publication | Frames it supplied |
|---|---|---|
| FSE'18 ReDoS artifact | Davis, Coghlan, Servant and Lee, ESEC/FSE 2018 | npm, PyPI |
| Lingua Franca | Davis, Michael, Coghlan, Servant and Lee, ESEC/FSE 2019 | Lingua Franca |
| RegexCompBench | Çakar et al., "Is Reuse All You Need? A Systematic Comparison of Regular Expression Composition Strategies", arXiv:2503.20579 | RegExLib |
| RegexReuseDB (Regex Reuse Database) | Çakar et al., the same work | RegexReuseDB |

The RegExLib patterns are submissions by users of the RegExLib library.

The frames are not weighted into one population. A "uniform" figure below is a
plain total of five equal samples of 100. It is not an estimate for "all
regexes".

### 2.2 The samples

| Sample | Size | Used for |
|---|---|---|
| Round 1 | 500 patterns, 100 per frame | Writing the codebook |
| Round 2, uniform | 500 patterns, 100 per frame | Every headline share below |
| Round 2, footgun add-on | 200 patterns chosen *because* they hold a footgun | Why footguns are used. Never mixed into a headline share |
| Call sites | 49 places in code, 43 distinct patterns | What the surrounding code does with the match |

### 2.3 How a pattern gets its labels

- A **codebook** lists the possible jobs and footgun purposes, with rules for
  choosing between them.
- A program reads facts off the **parse tree** (the structure of the pattern),
  such as "is there an anchor?" or "does the lazy repeat run up to fixed
  text?". These facts are deterministic.
- Two **AI coders**, working without seeing each other's answers, labelled the
  round 2 records under codebook version 2.
- The review that followed found faults in version 2, so the codebook was
  revised to version 3.3. **The labels reported here come from a deterministic
  version 3.3 decoder.** Version 3.3 has no independent coder agreement of its
  own on these records.

**Agreement** is measured with Cohen's kappa (κ). 1 means always the same
answer; 0 means no better than chance. Under version 2:

| Axis | n | κ between the two coders |
|---|---|---|
| Job, uniform sample | 500 | 0.989 (95% interval 0.978 to 0.998) |
| Footgun purpose, all uses | 464 | 0.966 |
| Backreference purpose only | 102 | 0.785 (0.657 to 0.909) |

**High agreement does not mean the labels are right.** It means both coders
followed the same rules. A follow-up review found that at least 11.6% of the
version 2 job labels on the uniform sample were wrong (interval 9.1 to 14.7).

Shares are given with **95% Wilson intervals**: a range that reflects how small
the sample is.

### 2.4 Known limitations

- The codebook and decoder were fitted to these records.
- The review and the fixes had the same author. About 1.1% of records (8 of
  700) are still known to be labelled wrongly.
- The two coders disagreed on how often a label "did not fit" (18.6% against
  2.3% of records; κ 0.19 on that flag).
- With 100 records per frame, a per-frame share of 90% has an interval of about
  83% to 94%.
- A human check is planned and has not been done.
- A pattern corpus oversamples interesting patterns compared with code.
- "Covered" below means *an instruction exists that states each construct*. It
  does **not** mean today's SafeX compiler accepts the pattern.

## 3. What people use regexes for

Round 2 uniform sample, 500 patterns.

| Job | Plain meaning | n | % | 95% interval |
|---|---|---|---|---|
| `EXTR` | Take a value that sits beside fixed text | 110 | 22.0 | 18.6 to 25.8 |
| `KW` | Look for fixed text | 77 | 15.4 | 12.5 to 18.8 |
| `VFMT` | Check that a whole value has a shape | 68 | 13.6 | 10.9 to 16.9 |
| `DELIM` | Get the region between marks | 55 | 11.0 | 8.5 to 14.0 |
| `EDGE` | Check a prefix or a suffix | 48 | 9.6 | 7.3 to 12.5 |
| `FFIND` | Find a shaped item in text | 30 | 6.0 | 4.2 to 8.4 |
| `CHR` | Find characters from a set | 27 | 5.4 | 3.7 to 7.7 |
| `PARSE` | Take a whole value apart | 26 | 5.2 | 3.6 to 7.5 |
| `TMPL` | Fixed words with holes | 17 | 3.4 | 2.1 to 5.4 |
| `ENUM` | One of a list | 13 | 2.6 | 1.5 to 4.4 |
| All others | Trim, split, find a doubled thing, several conditions, and so on | 29 | 5.8 | |

Grouped into families (the groups overlap, so they add to more than 100%):

| Family | % of patterns |
|---|---|
| Locate and take a value | 38.2 |
| Fixed text | 31.0 |
| Check a whole value | 26.8 |
| Work on a set of characters | 7.4 |

**RegExLib behaves differently.** 70 of its 100 patterns check a whole value,
against 12 to 21 in each of the four code-derived frames. It is a library of
validators that people publish, not a sample of what programs do.

**Call sites are simpler still.** Of 49 sites, 41 use a pattern that is just a
substring search or a scan for a set of characters. Only 6 of the 49 sites use
a pattern that captures anything. 49 sites is a very small sample.

## 4. Why people reach for the footguns

Across all 700 round 2 records, 249 hold a footgun, with 464 uses. In the
uniform 500 alone the figures are 49 records and 76 uses. The counts below use
all 700, so they show **the mix of reasons**, not how common footguns are.

### 4.1 Lazy quantifiers: mostly "stop at the first closer"

A lazy quantifier such as `.*?` means "take as little as you can". For
example, `\{memo:(.*?)\}` is meant to take the text between `{memo:` and the
first `}` after it.

| What the lazy repeat does | Uses (of 146) |
|---|---|
| Stops at a closer | 126 |
| Decides which of two parts gets the text | 12 |
| Nothing: removing the `?` changes nothing | 8 |

Of the 126 stops, 106 run up to fixed text: 85 written in the pattern (11 of
those are redundant, because the repeated set already excludes the closer) and
21 up to a closer stored earlier, such as a matching quote. The other 20 run
up to a lookahead (11), a set (6) or something else (3).

So one instruction, "take everything up to this stop", covers most of them.

### 4.2 Backreferences: most repeat one of a few fixed texts

A backreference such as `\1` means "the same text that group 1 matched". For
example, `([*_])word\1` wants `*word*` or `_word_`, but not `*word_`.

| Purpose | Uses | Of which the stored text is one of a small set |
|---|---|---|
| Closing mark equals opening mark | 63 | 55 |
| The same word returns | 17 | 4 |
| A doubled thing | 14 | 8 |
| The same indentation returns | 5 | 1 |
| Other | 3 | 2 |
| **Total** | **102** | **70 (69%)** |

"A small set" means at most 64 possible texts. Those 70 uses need no stored
text at all. SAFEX20 section 4.9 already specifies a construct for this:
capture one of a finite set, then ask for "the same" one. It is parsed but not
yet implemented.

```text
regex        ([*_])memo\1
readable     capture mark: one of "*", "_"
             "memo"
             the same mark
```

It means the same as one branch per stored text: `"*memo*"` or `"_memo_"`.

In 51 of the 75 records with a backreference, *every* use is of this finite
kind.

### 4.3 Lookarounds: one character of context, and three other wishes

A lookaround checks the text beside a match without taking it. For example,
`\d+(?= km)` means "digits that are followed by ` km`".

| What the lookaround wants | Uses (of 216) |
|---|---|
| Check one character of context | 132 |
| Keep a neighbour out of the reported match | 36 |
| Exclude a text (before, after, later in the value, or inside a repeat) | 31 |
| Require several conditions on the same text | 14 |
| Nothing: removing it changes nothing | 2 |
| Other | 1 |

The 31 exclusions are: 22 "must not be preceded or followed by this text", 3
"this text must not appear later" and 6 "any character, unless this text
starts here".

One character of context is the most frequent purpose in the add-on, but it is
much rarer in ordinary patterns: 9 uses in the uniform 500.

## 5. The proposed instruction set

Think of this as a **reduced instruction set** for patterns: a few small
operations that each do one thing, and that combine. Friendlier built-ins and
snippets lower into them.

The **readable form** shown below is illustrative. It borrows SAFEX20's wording
where that exists. Spellings are not decided, and not every line is accepted by
the current front end.

### 5.1 The core nine

| Instruction | Meaning | Invented example, readable form |
|---|---|---|
| `Lit` | These exact characters | `"ERROR: "` |
| `Set` | One character from a set | `one of "+", "-"` |
| `Run` | A repeat of one set | `at least 1 of digit` |
| `Alt` | One of several branches | `either "yes" or "no"` |
| `Opt` | Something that may be absent | `optional "-"` |
| `Rep` | A repeat of a group | `at least 1 of x`, where `x` is `"/"` then letters |
| `Edge` | The start or end of the text or of a line | `at the start of the text` |
| `Word` | A word boundary | `"cat" as a whole word` |
| `Take` | Name a piece of the match | `capture port: at least 1 of digit` |

These are ordinary, regular operations. None needs backtracking. On the
uniform sample they cover **453 of 500 patterns, 90.6%** (95% interval 87.7 to
92.9), and between 88% and 93% in every frame.

A whole invented pattern:

```text
at the start of the text
"port="
capture port: at least 1 of digit
```

### 5.2 The add-ons

#### `UpTo`: take the shortest run up to the first stop

*Replaces:* many lazy quantifiers, and many "anything but the closer" sets.

```text
regex        (?s)\{memo:(.*?)\}        (here "." also matches a newline)
readable     "{memo:", capture body: text up to "}", "}"
```

The stop may be one character or a longer text, such as `"*/"`. The stop
itself is not taken. SAFEX20 section 4.7 already specifies this as
`text up to`.

A lazy repeat and `UpTo` are **not** the same thing in general:

- **Something after the closer.** Take the regex `\{memo:(.*?)\}!` and the
  input `{memo:a} }!`. The lazy repeat tries the first `}`, finds no `!` after
  it, and carries on to the second `}`. `UpTo` stops at the first `}`, `!` does
  not follow, and there is no match.
- **Newlines.** In most regex dialects `.` does not match a newline unless a
  flag says so. SAFEX20 `text up to` does cross newlines. Without that flag, a
  rewrite differs on multi-line input.

#### `Peek1`: look at exactly one neighbouring character

*Replaces:* narrow lookarounds.

```text
regex        #\d+(?![A-Za-z])
readable     "#", at least 1 of digit, not before ascii letter
```

Looking one character away is a position test. It needs no memory and no
re-scanning. Be careful: replacing a *wider* lookaround with a one-character
one is not safe in general. A hand rewrite that tried it was refuted by a
counterexample.

#### `Without`: match this, but not that

*Replaces:* negative lookaheads that exclude text.

```text
regex        ^(?!.*old)[a-z_]+$
readable     lowercase ASCII letters or "_",
             without anything that contains "old"
```

#### `Both`: the same text must pass two tests

*Replaces:* stacked positive lookaheads.

```text
regex        (?s)^(?=.*\d)(?=.*[a-z]).{8,}$     ("." also matches a newline)
readable     all of:
                 text that contains an ASCII digit
                 text that contains a lowercase ASCII letter
                 text of at least 8 characters
```

`Without` and `Both` are needed mostly by validators. In the uniform sample,
each serves only 3 patterns.

#### `Same`: the stored text must return

*Replaces:* backreferences that store text which is not from a small set.

```text
regex        ^<<([a-z]+)>>[^<]*<</\1>>$
readable     whole text
             "<<", capture tag: between 1 and 20 of lowercase ascii letter, ">>"
             text up to "<"
             "<</", the same text as tag, ">>"
```

`Same` needs a bounded capture. SAFEX20 section 7.3 has the compiler derive the
bound from the capture's own structure (here, "between 1 and 20"). It also
allows this only from a fixed start, such as `whole text`.

The regex above has no limit, so the translation adds one. What a longer tag
should produce, **"no match" or a typed error**, is an open question.

Small finite cases do not need `Same`: they use `the same` (section 4.2).

#### `Focus`: match all of it, report this part

*Replaces:* lookarounds used to keep a neighbour out of the result.

```text
regex        (?<=price:)\d+
readable     "price:", focus on: at least 1 of digit
```

`Focus` is for **find, replace and split**. A test of a whole value has no
narrower result to report.

**Limit: `Focus` is not a drop-in replacement for a lookaround.** `Focus`
consumes its context. A lookaround does not. So find-all, replace and split give
different results when the contexts of two matches overlap. For example, split
`1,2,3` at each comma that has a digit on both sides:

- with a lookbehind and a lookahead, the text is cut twice: `1`, `2`, `3`;
- with a consuming "digit, focus on the comma, digit", the first match uses up
  the `2`, so the text is cut only once: `1`, `2,3`.

### 5.3 How far each step gets

The order of the steps was taken from the round 1 analysis and was reused
unchanged when round 2 was counted. Each row includes all rows above it. The
sample is the uniform 500.

These counts say only that an instruction states each construct. They do not
apply the restrictions of `Same` or the limit of `Focus` described above.

| Instructions available | Patterns covered | % | 95% interval | Gain |
|---|---|---|---|---|
| Core nine | 453 | 90.6 | 87.7 to 92.9 | |
| + `UpTo` | 476 | 95.2 | 93.0 to 96.8 | 4.6 points |
| + `Peek1` | 480 | 96.0 | 93.9 to 97.4 | 0.8 |
| + `Without`, `Both` | 484 | 96.8 | 94.9 to 98.0 | 0.8 |
| + `Same`, finite stored text | 488 | 97.6 | 95.9 to 98.6 | 0.8 |
| + `Same`, any stored text | 488 | 97.6 | 95.9 to 98.6 | 0.0 |
| + `Focus` | 493 | 98.6 | 97.1 to 99.3 | 1.0 |

`Focus` adds more than `Peek1` or `Without` even though it is counted last.

On the footgun add-on plus uniform records together (all 700, a deliberately
hard mix) the same steps run from 64.9% for the core to 97.1% with everything.
`Same` with any stored text matters there (90.4% to 93.0%).

How many of the 499 patterns that parse use each instruction:

| Instruction | Patterns | Instruction | Patterns |
|---|---|---|---|
| `Lit` | 452 | `UpTo` | 29 |
| `Set` | 381 | `Word` | 12 |
| `Run` | 330 | `Peek1` | 7 |
| `Take` | 286 | `Focus` | 5 |
| `Edge` | 227 | `Same` (finite) | 4 |
| `Alt` | 123 | `Both` | 3 |
| `Opt` | 103 | `Without` | 3 |
| `Rep` | 43 | | |

### 5.4 What is left out on purpose: ordered choice

Six patterns of 500 (**1.2%**) depend on **which alternative a backtracking
engine tries first**. Typically a lazy repeat is followed by something optional
that could take the same characters:

```text
regex        ^(.*?)!?$
```

Both "the final `!` belongs to the capture" and "it does not" can match. The
lazy mark picks one. No instruction above states that choice, and this proposal
does not add one. SafeX rejects ambiguity instead
([SAFEX20 section 6](SAFEX20-readable-pattern-language.md)).

One further pattern in the 500 does not parse. Together these are the 7 not
covered.

## 6. Design rules the data suggests (proposals)

1. **`UpTo` means "the shortest run to the first stop", always.** It needs its
   own definition. It is not automatically equal to a lazy repeat. In a search,
   a lazy repeat and "stop at the first closer" usually give the same match. In
   a whole-value check they can differ: the lazy repeat may run *past* the
   first closer if that is the only way to reach the end. Hand rewrites showed
   this: of 26 lazy-repeat rewrites that passed with evidence, 20 held only for
   searching. So a translator must check which kind of call it is rewriting.
2. **The stop may be a text, not only a character.** Some rewrites could not be
   written with a single-character set.
3. **Finite backreferences use the existing construct.** `capture NAME: one of
   ...` then `the same NAME` (SAFEX20 section 4.9) covers them. Some hand
   rewrites in the study also used one capture name in two branches. Nobody has
   checked whether all of those can be written with the section 4.9 construct.
   Only if some cannot would SAFEX20's unique-name rule (section 4.8) need a
   second look.
4. **Budgets are stated in the language.** It is tempting to learn a length
   limit from example strings. A separate bound study showed why not. A bound
   that fits the recorded strings often exists (for 671 lazy uses in the
   open-source set; median 38, largest 394). But for 709 of 751 bounded
   footgun uses in the open-source set (strict level), and for 125 of 170 in
   RegExLib, a longer input built from the pattern told the bounded form apart
   from the original. **The bound described the test strings, not the
   pattern.** So a limit is chosen by the author, or defaulted by the language.
5. **`Same` has a maximum length**, for the same reason. A cap is a budget, not
   a fact discovered about the pattern. SAFEX20 section 7.3 says the compiler
   derives it from the capture's structure; a stated length is never trusted on
   its own.
6. **`Focus` is only for find, replace and split**, and only replaces a
   lookaround where match contexts cannot overlap (section 5.2).

**Caveats on the hand rewrites.** The rewrite and bound figures in this section
come from a separate study. One worker wrote the rewrites. It used different
samples (40 open-source and 40 RegExLib patterns). "Passed" means agreement on
a finite set of strings only, not equivalence. No second worker has checked
them.

### 6.1 Owner decisions already taken (draft decisions, not yet built)

- **Fusing steps will never change the budget.** The engine may fuse several
  instructions into one faster step. The budget will still be charged as if the
  unfused program ran. So success or exhaustion will be the same on every tier.
- **The regex front end will refuse open-sided backreferences.** An example is
  `([a-z]+)~\1`, where nothing closes the repeated word, so it also matches
  `an~an` inside `an~and`. A separate **migration report** will offer a closed
  form. The front end will never silently change meaning.

## 7. Planner evidence

A **planner** picks how to run each part of a pattern, as a database picks how
to run a query. It may change speed. It must not change answers or budget
outcomes ([SAFEX26](SAFEX26-execution-plans-and-simd-compilation.md)).

### 7.1 Slice by slice

Cut a pattern at its top level into **slices**, such as "this fixed text", "a
run of digits", "scan to a stop". Give each slice the cheapest method that can
run it. The table shows the costliest slice each pattern needs.

| The pattern needs at most | Share of patterns | Cumulative |
|---|---|---|
| Position tests only | 0.2% | 0.2% |
| Compares and byte-set scans | 41.4% | 41.6% |
| ... plus scan-to-a-stop | 23.6% | **65.2%** |
| ... plus multi-substring search, branch per stored value, `Focus` | 6.6% | 71.8% |
| ... plus a small automaton for one slice | 27.4% | 99.2% |
| ... plus a product of automata | 0.6% | 99.8% |

The rest needs something special.

So **65% need nothing costlier than compares, byte-set scans and
scan-to-a-stop**. In the four code frames the figure is 72 to 76 of 100. Treat
it as an **upper estimate**: the analysis assumes slices can be run one after
another, and it did not check that each boundary is unambiguous.

A **prefilter** is a cheap first search for text that must be there. Of the 345
patterns that are not already a plain substring or byte-set search, **267
(77%)** hold fixed text to prefilter on.

### 7.2 One method for the whole pattern

If the planner could only choose once per pattern:

| Method | Share | 95% interval |
|---|---|---|
| Substring search | 24.6% | 21.0 to 28.6 |
| Byte-set scan | 6.2% | 4.4 to 8.7 |
| A finite automaton (yes or no, or the span) | 15.0% | 12.1 to 18.4 |
| An automaton that reports positions | 51.8% | 47.4 to 56.1 |
| A product of automata (`Without`, `Both`) | 1.0% | 0.4 to 2.3 |
| Special (ordered choice, stored text) | 1.2% | 0.6 to 2.6 |

Half the patterns need positions, usually because a piece is named, not because
matching is hard. That is the argument for planning by slice.

### 7.3 Call sites

| What the code does | Sites | Substring | Byte-set | Automaton, no positions | Positions |
|---|---|---|---|---|---|
| Find | 16 | 8 | 4 | 1 | 3 |
| Replace | 14 | 7 | 6 | 1 | 0 |
| Test | 13 | 7 | 5 | 0 | 1 |
| Split | 6 | 1 | 3 | 1 | 1 |
| **Total** | **49** | **23** | **18** | **3** | **5** |

41 of 49 need only a substring search or a byte-set scan.

### 7.4 A data-parallel lowering (design sketch, unmeasured)

**SIMD** processes many bytes with one instruction. A **bitstream** view makes,
for each character class, one bit per input byte: 1 where the byte belongs.
Matching then becomes arithmetic on long bit rows.

This table is a design idea to be tested. **No speed figure supports it yet.**

| Instruction | Lowering | Note |
|---|---|---|
| `Set` | A class mask: one bit per byte | The basic ingredient |
| `Lit` | Shift-and over masks | Or a substring search |
| `Run` | Carry or scan over a mask | |
| `UpTo` | Carry or scan to the next stop bit | A text stop is first found like `Lit` |
| `Alt`, `Opt` | OR of streams | |
| `Rep` | Repeated stream steps, or a small automaton | |
| `Edge`, `Word`, `Peek1` | Shift a mask by one and AND it | |
| `Without` | AND-NOT of streams | Cost unmeasured. See the caution below |
| `Both` | AND of streams | Cost unmeasured. See the caution below |
| `Take`, `Focus` | A second pass to recover spans | Streams find where matches end, not which span |
| `Same`, finite | Becomes `Alt` | |
| `Same`, any text | A scalar check on candidate positions | |
| Ordered choice | Unsupported | |

**Caution.** Combining two "a match ends here" streams with AND (`Both`) or
AND-NOT (`Without`) is only correct when both matches are known to start at the
same place, as in a whole-value check. In a search, the starts must also be tied
together. This needs a prototype and a
proof or differential test before it is relied on.

## 8. Snippet-library candidates

Larger shapes should be **SafeX snippets** that lower into the instructions,
not new instructions ([SAFEX23](SAFEX23-snippets-and-modules.md)). Several
already exist as standard built-ins
([SAFEX22](SAFEX22-standard-built-ins.md)).

The counts come from a **rough keyword tagger** over pattern text. They are
exploratory.

| Shape | Round 2 (of 500) | Round 1 (of 500) | Mostly used to |
|---|---|---|---|
| HTML or XML tag or entity | 44 | 45 | Take a value or a region |
| `key=value`, `key: value` | 26 | 15 | Take a value or a region |
| Quoted string | 19 | 14 | Take a value or a region |
| URL or scheme | 18 | 24 | Take a value |
| Identifier or word | 17 | 17 | Take a value |
| Number | 16 | 10 | Take a value, check an edge |
| File path or extension | 15 | 37 | Take a value |
| UUID shape | 5 | 0 | Check a shape |
| Email address | 5 | 5 | Check a shape (4 of 5 in round 2 are from RegExLib) |
| IPv4 address | 1 | 2 | Not stated |

Round 1's path count was inflated by machine-generated file patterns that a
corrected frame removed.

Two readings:

- **The shapes code needs most are structural.** Tags, key and value, quoted
  strings and paths are all "find an opener, take up to a closer". They are
  built from `Lit`, `UpTo` and `Take`. A quoted string with escapes is a good
  first snippet, because people write it in several different ways.
- **Classic formats are rare outside validator libraries.** Email, IPv4 and
  UUID belong in the library because users expect them and they are hard to
  write. The corpus does not show heavy use.

## 9. Relation to the existing specs

| Proposed here | Existing spec text | Difference to settle |
|---|---|---|
| `UpTo` | SAFEX20 4.7 `text up to`; SAFEX21 `ScanUpTo` | Same idea. Literal-set stops only. No stored or general stop |
| `Peek1`, `Word` | SAFEX20 4.9 `before`, `after`, `as a whole word` | SAFEX20 allows a bounded context wider than one character |
| `Without` | SAFEX20 4.9 `X, except Y` | `Y` is a set of texts there; "contains" style exclusions need more |
| `Both` | SAFEX20 4.9 `all of:` | Specified, not implemented |
| `Same`, finite stored text | SAFEX20 4.9 `capture NAME: one of` then `the same NAME` | Already specified; parsed, not implemented |
| `Same`, any stored text | SAFEX20 7.3 `the same text as` | The compiler derives the length bound; an author's stated length is never trusted alone. Fixed-start scopes only (`whole text`, `at the start of the text`, `each line`), and only `matches` and `find`: no find-all, split or replace. Open proof obligation; not implemented. Cap exceeded: "no match" or typed error is open |
| `Focus` | No direct equivalent | New, unless captures plus `before`/`after` are judged enough. It consumes context, so it differs from them when contexts overlap |
| No ordered choice | SAFEX20 sections 1 and 10 | Agrees |

Related: the instructions would live in the VM layer of
[SAFEX21](SAFEX21-pattern-vm.md), with SafeX syntax as one front end.

## 10. Next steps: the planned paper-1 evidence

This study's weakest point is that intent comes from labels. The planned paper
therefore says plainly that **intent is AI-inferred**, and moves its claims to
**behaviour that a machine can check**.

1. **Automaton equivalence** for regular patterns: prove the SafeX form and the
   regex accept the same language, with match boundaries and captures handled
   explicitly.
2. **Differential runs** for the rest: run both on the same inputs and compare.
   Agreement on finite inputs is evidence, not proof.
3. **Safety under budgets:** every translated pattern either finishes within
   its stated budget or fails with a typed error.
4. **Unit tests of real projects:** for a sample of open-source projects,
   replace the regex with SafeX and run the project's own tests, in a sandbox.
   Count only regexes the tests **demonstrably exercise**. A *mutation check*
   shows this: break the regex on purpose and see that a test fails.
5. **A mask-semantics prototype** to test section 7.4.

Refusals and failures are reported alongside successes.

## 11. Open questions

- Should ordered choice stay unsupported, or get an explicit "shortest" marker
  with a budget?
- What are the final readable spellings?
- What default limits should `UpTo` and `Same` have?
- When a `Same` cap is exceeded, is that "no match" or a typed error?
- Is `Focus` a separate instruction, or a rule about which capture is reported?
- Do the shares hold on a fresh sample that the rules were not fitted to?
