# chief-of-staff-skill-parser

Fail-closed parser for D18 Level 1 `SKILL.md` agents. It reuses the repository
CommonMark AST and the shared `chief-of-staff-agent-manifest` contract, produces
a typed schema-shaped manifest, and derives sorted least-privilege Deno flags.

An H1 title, descriptive first paragraph, and `## Capabilities needed` and
`## Tools needed` sections are required. The issue's zero-frontmatter form is valid; identity and safe
defaults are inferred. Optional `---` frontmatter accepts only `agent`,
`description`, `privilege_tier`, `reads`, `writes`,
`message_schema_versions`, and `restart_policy`. The parser emits manifest v3
and defaults every declared channel to payload schema version 1. Authors can
override all channel versions with a complete list such as
`message_schema_versions: [requests=1, responses=2]`; missing, extra, duplicate,
malformed, or zero-valued entries fail closed.

Capability bullets use `category:action:target`, optionally followed by
` | justification`. Use `- none` for an explicit empty capability profile.

`net:dns` takes one exact DNS name and `net:connect` one exact `name:port`.
Wildcards, IP literals and a missing port are refused, by the same check the
agent manifest applies (D18V V-A0).

`net:listen` is refused (`UnsupportedCapability`): skills cannot listen yet.
There is no listen grammar, and Deno's `--allow-net` would also grant outbound
connections.

Each target names one thing:

| Capability | Target | Flag |
|---|---|---|
| `fs:read`, `fs:write` | an absolute path or a `~/` path; no `.`, `..` or empty component, no wildcard, nothing at or below `/proc`, `/sys` or `/dev` | `--allow-read`, `--allow-write`; a `~/` path gets no flag |
| `proc:exec` | a program name or an absolute path, printable ASCII; no wildcard, `..` or whitespace | `--allow-run` |
| `env:read` | one variable name, `[A-Za-z_][A-Za-z0-9_]*`, not starting `LD_` or `DYLD_` | `--allow-env` |

No target may hold a comma, a backslash, a control character or an invisible
format character (bidi controls, zero-width characters and the like).

A bare `~` is refused and `/` is refused, but the parser cannot detect that an
absolute path such as `/home/alice` is a home directory.

Two combinations are refused (`ConflictingCapabilities`): any `env:read` in a
skill that declares `proc:exec`, and a `proc:exec` absolute path that is equal
to or below one of the skill's `fs:write` directories.

A `~/` path is accepted but gets no Deno flag. A launcher that wants to grant
it must expand `~` from the operator's home, never from a value the agent or
skill can set, and then re-validate the result: refuse a comma in the expanded
path, which would split Deno's list, and refuse a home of `/`, which would
grant the whole disk.

`proc:fork`, `proc:signal`, `env:write`, `fs:list`, `fs:create`, `fs:delete` and
every `ffi` action are refused (`UnsupportedCapability`), because the only Deno
flag for each grants more than it says (D18 lists what).

Some grants are still wider than their words, because Deno cannot narrow them:
`env:read` also lets the variable be set and deleted, and child processes
inherit the value; `fs:write` also allows removing and renaming; and a
directory grant covers everything below it.

In the derived flags, `--allow-net` names the `net:connect` targets only. A
`net:dns` declaration adds nothing, because a port-less entry would allow every
port and a connect grant already resolves its own host name.

Tool bullets are D18D tool identifiers, one per line, and become manifest
`allowed_tools`. Use `- none` for an explicit empty tool surface. Identifiers
must be namespaced (`artifact.write`, never `artifact`): a bare namespace names
no tool and would invite prefix matching in the broker, which is how one
declared tool becomes a whole namespace. Tools are sorted, so two skills
declaring the same set generate byte-identical manifests.

The section is **required**, not optional. Manifest v3 requires `allowed_tools`
so that "calls no tools" is declared rather than defaulted into; letting an
absent section mean an empty list would move that default one layer up and undo
it.

```markdown
## Tools needed
- artifact.write
- context.append_entry
```

## Validation

```sh
sh chief-of-staff-skill-parser/BUILD
```
