# engram-core

`engram-core` is the headless Rust engine for Engram-style study apps. It owns
the durable learning model, Anki-style scheduler state transitions, session queues, session reducers,
and deck statistics. It does not own UI, persistence, platform storage,
timestamps, random IDs, Mosaic components, or native shell code.

This mirrors the VisiCalc split:

```text
React / Mosaic / SwiftUI / Compose / Flutter / Qt / XAML
        |
        v
engram-wasm / engram-capi                 facade crates, future
        |
        v
engram-core                               cards, reviews, sessions, scheduling
```

The portability bar is deliberately strict: no I/O, no globals, no platform
conditionals, and no unsafe code. Frontends pass timestamps and IDs in through
commands so the core stays deterministic and easy to test.

Serialization derives live behind the optional `serde` feature. Facade crates
such as `engram-wasm` and `engram-capi` can enable that feature when they need
to exchange JSON snapshots with JavaScript or native host code.

## Boundary

This crate owns:

- decks, cards, progress, sessions, and reviews
- Anki-style review scheduling over new, learning, review, and relearning states
- due/new card queue assembly, including Anki-style parent deck scopes and
  imported new-card position ordering when a caller passes full `AppState`
- review-log-aware daily limit accounting
- optional note/template lineage on durable cards
- Anki-style Cloze note generation from `{{cloze:Field}}` templates
- note-type field rename migration for templates and required fields
- card browser search/filter evaluation
- versioned Engram JSON backup snapshots
- round-trippable card CSV import/export helpers
- Anki-compatible Basic TSV card export
- note-backed Anki Basic, Basic-and-reversed, Cloze, and custom-field TSV import/export
- durable media asset state plus reducer commands for host-managed copy/prune flows
- note-owned tag edit commands, including card-ID-targeted browser bulk actions
- active review-session progress counts
- deck-scoped review-history summaries
- pure state transitions
- derived study stats

`EngramCommand::RateCard` uses `DeckOptions::default()` and routes through the
scheduler state machine. Hosts that already expose deck-specific options can
dispatch `EngramCommand::RateCardWithOptions` to provide learning steps,
graduating/easy intervals, review limits, and lapse behavior without forking the
review logic.
Deck options also carry Anki-style initial ease factor, maximum interval,
review interval modifier, hard interval multiplier, easy bonus multiplier,
leech threshold, and leech action settings, so hosts can keep deck-specific
scheduler tuning in the shared Rust core.
When a deck option preset supplies a valid 21-value FSRS parameter vector, the
same scheduler records FSRS stability/difficulty on card progress and uses FSRS
intervals for review cards and cards graduating into review. Decks without valid
FSRS parameters keep the existing Anki-style SM-2-compatible scheduling path.
`EngramCommand::SetDeckOptions` inserts or replaces a stored deck option preset,
letting settings screens update the same options that queue building and
`RateCard` use.
The slice-based queue/stat helpers keep their exact deck-ID behavior for legacy
callers, while the state-aware helpers, review-history summaries, and
deck-scope collection helpers include child decks whose names use Anki's
`Parent::Child` hierarchy. Facade crates use the state-aware helpers so
studying, inspecting, or exporting a parent deck includes its descendants across
web and native shells.

Review-control commands such as `SuspendCard`, `UnsuspendCard`, `BuryCard`,
`BuryCardSiblings`, `UnburyCard`, `SetCardFlag`, `MarkCard`, and `UnmarkCard`
also live here. They hide cards from queues and active sessions or store review
metadata in the core reducer so web, Mosaic, and native shells all share the
same behavior.
Media commands such as `UpsertMediaAsset`, `DeleteMediaAsset`, and
`DeleteMediaAssets` update `AppState.media_assets` in the same reducer, giving
every shell one deterministic place to copy newly attached media, replace
imported payloads, or prune unreferenced assets after a host-side media analysis
pass.
Media payloads can also carry `ExternalSourceTarget::Media` records so package
importers can preserve their archive-level provenance without making shell code
package-aware. Media delete/prune commands clear those media provenance records
with the asset, preventing stale package-source links after host cleanup flows.
Tag commands such as `AddNoteTags`, `RemoveNoteTags`, `AddCardTags`, and
`RemoveCardTags` mutate note-owned tags through the shared reducer. The card
forms resolve lineaged cards back to their notes, matching Anki's tag model
while letting collection browsers dispatch actions by selected card ID.

Reviews carry optional answer-time durations for Anki-compatible revlog export,
plus previous/resulting progress snapshots, sibling-progress snapshots, and
active-session snapshots. `UndoLastReview` uses those snapshots to remove the
newest snapshot-backed review in a session, restore card progress, adjust
session counters, and return the active session to its pre-review queue. Legacy
reviews without snapshots are left unchanged because there is no reliable prior
progress to restore. Review-history summaries ignore imported Anki manual
reschedule revlog rows (`ease = 0`) so they do not inflate answer counts or
accuracy.
When a review card lapses at the configured Anki-style leech threshold, the
reducer records a leech event, adds the `leech` tag to the lineaged note, and
suspends the card when the deck option requests Anki's suspend action. Undo
restores both the previous progress and the previous note tags.
Imported Anki filtered decks with `resched=false` are treated as preview-style
sessions: the review is logged and session counters advance, but card progress,
leech handling, and sibling burying are left unchanged.
`rebuild_filtered_deck` and `empty_filtered_deck` provide the shared custom
study primitive for hosts: rebuild materializes an Anki-browser search into a
temporary filtered deck while recording each card's original deck, and empty
restores those cards back to their original decks while clearing temporary
membership metadata. The C and WASM facades expose the same operations so web,
Electron, Qt, XAML, SwiftUI, and other Mosaic hosts can call the core behavior
without reimplementing filtered-deck membership.
Deleting imported decks, notes, or cards now preserves generic
`ExternalSourceTarget::Deleted` tombstones with the original source ID, so
package boundaries such as APKG can emit deletion markers without teaching the
core about that package format.

`search_cards` provides the first shared collection-browser query layer. It
supports plain text terms against Anki-style note field content, falling back to
standalone card front/back text only when a card has no note lineage, plus
Anki-style `w:`, `nc:`, `sc:`, and `re:` text modifiers, field-scoped regex
searches such as `front:re:...`, tag regexes, `deck:`, `preset:`, `note:`,
`noteType:`, `card:`, `cid:`, `nid:`, `did:`, `mid:`, `front:`, `back:`,
`tag:`, `state:`, `is:`, `flag:`, `marked:`, `prop:`, `added:`, `edited:`,
`introduced:`, `rated:`, `resched:`, and `dupe:` filters. `note:` / `noteType:`
and `card:` / `template:` use Anki-style exact-or-wildcard name matching.
`tag:*` follows Anki's universal-tag search behavior, `tag:none` finds cards
whose note has no tags, and `tag:nc:` matches tags without combining marks.
Ordinary text, field, tag, deck, note type, and template matching folds ASCII
case only; `w:` and `re:` use Unicode-aware regex case-insensitive matching.
`preset:` resolves
imported Anki deck-option preset names from preserved collection metadata, while
imported Anki card-state filters use preserved type/queue metadata when
available, `flag:` uses preserved Anki card flags, `is:marked` recognizes
Anki's `marked` note tag, and `prop:due` uses imported Anki due metadata,
including review/day-learning scheduler days and learning queue seconds.
`added:` uses imported Anki card-id timestamps when available. `prop:pos` /
`prop:position` uses imported Anki new-card queue positions when available, and
state-aware queue builders use the same positions when ordering imported new
cards for study.
For imported filtered-deck cards, `deck:` also matches the preserved original
deck ID/name; native filtered-deck cards use the same behavior when their
temporary membership records store an original Engram deck key.
Imported Anki card-row metrics also power `prop:ivl`, `prop:reps`,
`prop:lapses`, and `prop:ease` searches when preserved source data is present.
When the shared reducer locally rates, buries, suspends, unburies, unsuspends,
or flags a card, it clears the stale imported card-row fields that would
otherwise override current Engram progress in browser searches or APKG export.
`dupe:notetype,text` compares Anki-style first-field text, using preserved
imported sort fields when available.
Unknown `key:value` searches fall back to Anki-style note field searches, so
custom fields such as `Extra:` work alongside built-in `front:` and `back:`
filters. Imported Anki card custom data can be searched with
`has-cd:key`, numeric `prop:cdn:key>5`, and scalar string
`prop:cds:key=value` filters, including values preserved in Anki's nested
`cd` card data payload.
`prop:rated` accepts Anki-style answer-button suffixes such as
`prop:rated<-7:again`; imported Anki FSRS card data powers stability,
difficulty, and retrievability searches with `prop:s`, `prop:d`, and `prop:r`.
Native Engram FSRS progress uses those same browser filters when present.
Imported Anki revlog metadata powers manual reschedule searches with `resched:`
and `prop:resched`; imported Anki queue metadata also powers
`is:buried-manually` and `is:buried-sibling`; relearning cards match both
`is:learn` and `is:review`
for Anki-style lapsed-card queries. `introduced:` ignores imported manual
reschedule rows when finding a card's first real review. Recent-day filters
treat `:0` as Anki does: an alias for a one-day window. Terms inside a group
use implicit AND, `OR` joins groups, parentheses group subexpressions, and
leading `-` negates a term or group.

Patterns typed into a search (`re:`, `w:` and `*`/`_` terms) share one matching
budget per search, which grows with the cards and text searched and not with the
number of terms. A query is also limited in length (262,144 bytes), in terms
(1,000) and in how large its compiled patterns may be together. A pattern that
is too large to compile or too expensive to run makes the search return a
`SearchError` saying so, rather than a shorter result list.

`materialize_generated_card` turns a note-template `GeneratedCard` into a
durable `Card` with note/template lineage. Cloze templates using
`{{cloze:Field}}` or filtered forms such as `{{type:cloze:Field}}` generate one
card per Anki-style `{{c1::text::hint}}` ordinal, render sections and
`FrontSide`, expose Anki-style special fields such as `Tags`, `Type`, `Deck`,
`Subdeck`, `Card`, `CardFlag`, and `CardID`, and preserve the cloze ordinal in
lineage. Templates can require all listed fields or any one listed field,
matching Anki model `req` rules for optional card generation. Templates may also
carry an optional deck override so generated sibling cards and their `Deck` /
`Subdeck` special fields can follow Anki-style template-level deck routing.
`BuryCardSiblings` uses lineage to bury same-note sibling cards until a
host-supplied boundary.
`RateCardAndBurySiblings` and `RateCardWithOptionsAndBurySiblings` apply that
behavior atomically during review and record undo snapshots, matching the shared
behavior Anki-like review screens need.
`EngramCommand::UpsertNoteType` can insert or replace note types and optionally
resync generated cards for existing notes of that type, while
`EngramCommand::DeleteNoteType` removes the note type, its notes, and only their
lineaged generated cards.
`NoteType::stylesheet` carries optional shared card styling text for imported
or native note models without forcing every host to preserve backend-specific
model JSON.
`EngramCommand::UpsertNote` can optionally materialize generated cards from the
note type while preserving progress for stable generated card IDs, and
`EngramCommand::DeleteNote` cascades only the note's lineaged generated cards.
`rename_note_type_field` and `EngramCommand::RenameNoteTypeField` keep field
IDs stable while migrating template references, Cloze references, and
required-field names to the new display name.

`create_engram_snapshot` and `restore_engram_snapshot` own the portable Engram
backup shape. Backups include durable collection data and clear any live
`active_session` when restored.

`export_cards_csv` and `import_cards_csv` provide a strict card CSV round-trip
format with the header `id,deckId,front,back,createdAt`. `import_basic_cards_csv`
accepts simpler `front,back` rows and uses host-supplied deck/timestamp/ID
prefix options to create deterministic cards.
`export_cards_anki_basic_tsv` and `import_anki_basic_tsv` cover Anki Basic
front/back text files with import headers (`#separator`, `#html`, `#notetype`,
`#deck`, and `#columns`) and quoted fields containing separators, newlines, or
quotes. `#html:false` imports field text as escaped plain text, while
`#html:true` preserves markup in imported fields. Named Anki separators include
tab, comma, semicolon, pipe, colon, and space, plus single-character custom
separators.
`import_anki_notes_tsv` and `export_notes_anki_tsv` use the note/template model
instead: imported Basic rows produce `NoteType`, `Note`, and materialized
lineage cards, Basic-and-reversed note types produce forward and reverse
sibling cards, Basic optional-reversed note types honor Anki's `Add Reverse`
field, Basic type-in-answer note types preserve `{{type:Back}}` typed answer
prompts, and Cloze rows produce cloze note models plus one generated card per
cloze ordinal. Custom note-type rows preserve arbitrary field columns and
Anki's Tags column as note data; imported `#tags:` headers are merged into each
row's note tags, and `#tags column:N` can mark any one-based text column as the
row's tag source. `#deck:` and `#deck column:N` populate imported note and
generated-card deck IDs with the host-selected deck as a fallback.
`#guid column:N` preserves Anki text GUIDs as `anki-text` note provenance
records without changing generated Engram note IDs. `#notetype column:N` allows
one text import to create multiple Basic, Basic-and-reversed, Basic
type-in-answer, Cloze, or custom note models from row metadata. Custom rows
generate no cards until a real template is available because Anki text exports
do not carry template definitions. Note-backed text import uses the same
`#html:false` plain-text escaping and `#html:true` markup preservation as Basic
front/back import.

`get_active_session_progress` derives the shared review UI counters from
`AppState`: total cards, one-based current position, remaining cards, reviewed
and correct counts, reveal state, and completion. Hosts should render these
counts instead of recomputing progress differently per platform.

`get_daily_study_limit_usage` derives how many new-card introductions and
review reps have already happened inside a host-provided day window.
`build_session_queue_with_daily_limits` uses that usage to subtract from
`DeckOptions` before assembling due and new cards, so daily limits are shared
across web, Mosaic, and native shells.

`get_deck_stats` includes due, new, learning, mastered, suspended, and buried
counts so deck overviews and collection browsers can render hidden-card state
from the same core calculation.

`summarize_review_history` derives deck-scoped review history for a timestamp
range from the durable review log. It returns total reviews, correct reviews,
unique reviewed cards, per-rating counts, and first/last review timestamps so
web and native shells can render stats without reimplementing log aggregation.

This crate does not own:

- IndexedDB, SQLite, files, or cloud sync
- React, Mosaic, native widgets, or Paint VM
- ID generation or wall-clock access
- authored language content graphs

The larger language app uses the sibling `language-core` crate for scripts,
lexemes, grammar concepts, etymology edges, and lesson graphs, while this crate
remains the memory/review engine those learning items can use.
