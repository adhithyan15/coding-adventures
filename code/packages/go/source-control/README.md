# go/source-control — the change port

One narrow question, asked through one interface: **which paths changed
between two revisions?** Nothing in this package belongs to any particular
storage system. Git, Mercurial, a system that doesn't exist yet, or a cloud
drive pretending to be version control can each answer through an adapter,
and the code asking can't tell which one did.

Specified by [KILN19](../../../specs/KILN19-source-control-port.md), as part
of Kiln's ports-and-adapters roadmap ([KILN18](../../../specs/KILN18-hermetic-verified-roadmap.md) §3.1).

## How it fits

```text
build tool / Kiln ──▶ ChangesOrEverything ──▶ ChangeProvider
                              │                  ├── go/source-control-git (separate module)
                              │                  ├── ChangeList (kiln.change-list/1 bytes)
                              │                  └── simulated (tests)
                              └──▶ Recorder (injected: logs, metrics, Discard)
```

## Built so callers can't come to depend on the details

- **Revisions are opaque tokens.** The port never parses them.
- **Three change kinds:** added, modified, deleted. Adapters translate
  renames, copies and type changes into those three.
- **One canonical answer.** Results are sorted and deduplicated, and every
  path is validated.
- **Hidden fields.** Accessors return copies.
- **Closed enums for failures** (`Problem`, `Outcome`). Error text never
  echoes outside data.
- **No `fmt`, and no inline sentences.** Machine tokens live in `tokens.go`,
  and every sentence a person reads lives in the `Messages` catalog in
  `messages.go`. Tests enforce both rules.

## Usage

```go
from, _ := sourcecontrol.NewRevision("origin/main")
to, _ := sourcecontrol.NewRevision("HEAD")
q := sourcecontrol.Query{From: from, To: to}

// The composer picks the provider and the recorder.
set, outcome := sourcecontrol.ChangesOrEverything(ctx, provider, q,
	sourcecontrol.DefaultLimits(), recorder)
if set.IsEverything() {
	// rebuild everything; outcome says why (or that the provider said so)
}
for _, ch := range set.Changes() {
	_ = ch.Path // "code/a.go"
	_ = ch.Kind // sourcecontrol.Added / Modified / Deleted
}
```

A change list handed over by CI:

```text
kiln.change-list/1
from origin/main
to HEAD
added code/new.go
modified docs/a b.md
```

```go
p := sourcecontrol.ChangeList{Data: data, Limits: sourcecontrol.DefaultLimits()}
```

## Testing

```sh
go test -count=1 -coverpkg=./... -cover ./...   # 100% of statements
go test -run=^$ -fuzz=FuzzChangeList -fuzztime=300000x .
```
