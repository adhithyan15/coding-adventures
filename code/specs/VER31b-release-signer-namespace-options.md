# VER31b — Release Signer Namespace Option Parsing

**Status:** bounded implementation clarification for the adopted VER31 §9.1
contract. This document specifies parser compatibility and verifier input
transport only. It does not revise signer authorization, create a signer or
policy, or make a release-gate claim.

**Parent:** [VER31](VER31-tiered-release-standard.md), especially §9.1 and §9.6.
**Implementation row:** LV-007a1 in the [VER backlog](VER-BACKLOG.md).

## 1. Purpose and boundary

VER31 §9.1 documents an OpenSSH `allowed_signers` option with four comma-
separated namespaces inside quotes:

```text
namespaces="git,coding-adventures-statement,coding-adventures-buckets,coding-adventures-signers"
```

The current release gate splits the option field on every comma. It therefore
rejects the documented value even though OpenSSH accepts it. This clarification
defines the small syntax that the repository-side checker must recognize so
that the documented row passes the pre-parser and the supplied text is handed
to OpenSSH unchanged. Parser compatibility alone does not promise that every
accepted compatibility spelling is interoperable with OpenSSH.

This is not a new authorization language. The checker continues to require
security-key (`sk-*`) key types and the existing revision, principal, signature
namespace, and hardware-presence/verification rules. It does not decide whether
a signer is authorized for a namespace by interpreting namespace patterns;
OpenSSH evaluates the original allowed-signers data for the requested namespace.

## 2. Accepted signer-line forms

After the existing comment and blank-line handling, a signer line has a
principal, an optional single option field, a security-key type, a key blob,
and an optional trailing key comment:

```text
principal sk-key-type base64-key [comment ...]
principal namespaces=namespace sk-key-type base64-key [comment ...]
principal namespaces="namespace" sk-key-type base64-key [comment ...]
principal namespaces="namespace,namespace,..." sk-key-type base64-key [comment ...]
```

The principal, key type, key blob, and trailing comment retain their existing
VER31 §9.1 meanings. Both the bare and quoted spelling of a single namespace
remain accepted. A namespace-list option is one option value: commas between
nonempty namespace members are part of its quoted value, not separators between
options. The documented four-member value above is an accepted instance.

For this parser contract, a namespace member is a nonempty printable ASCII
token excluding comma, double quote, and whitespace. There is no quote-escape
syntax. This restriction makes the option value unambiguous; it does not
interpret namespace contents as a glob or authorization rule. No-option rows
remain valid and mean that OpenSSH applies its ordinary matching behavior.

The option field is either absent or consists of exactly one `namespaces=`
option. The option name is ASCII-case-insensitive; the checker preserves its
original spelling and the original namespace-value bytes when passing the
provided text to OpenSSH. If quoted, the opening quote must be the first value
character, one closing quote must terminate the field, and no character may
follow that quote inside the field. If unquoted, the repository pre-parser
continues to accept one namespace member for compatibility, and that value
cannot contain a comma. This bare spelling is a parser compatibility form,
not an OpenSSH interoperability promise: OpenSSH may refuse a bare value that
does not use its required quoted syntax. Key comments begin only after the key
blob, so a trailing key comment is not parsed as an option.

## 3. Required refusals

The checker refuses a signer line with any of the following, using its existing
signer-format refusal path:

- an unknown appended option, such as
  `namespaces="git,buckets",valid-after="20260101"`;
- a second `namespaces=` option, whether repeated or appended after a quoted
  list, regardless of ASCII letter casing;
- an unmatched quote, an empty quoted value, a quote in a bare value, or junk
  after the closing quote;
- an empty list member, including a leading comma, trailing comma, or
  consecutive commas;
- an empty file, a missing revision, malformed key fields, or a key type that
  is not an accepted security key. Existing revision-chain behavior is
  unchanged.

The parser must distinguish commas inside the quoted namespace value from any
comma that attempts to introduce another top-level option. Since this
clarification allows no option other than `namespaces=`, every appended option
is refused, even if OpenSSH itself recognizes it. The existing rule that
`verify-required` is enforced by parsed hardware-signature flags remains in
force; do not weaken that check to accommodate option syntax.

## 4. Exact verifier input bytes

At the `ssh_verify` function boundary, the allowed-signers and signature
temporary files must contain the exact UTF-8 encoding of the strings provided
to that function. Use binary writes (`write_bytes`), not `write_text`; do not
strip, normalize line endings, add a final newline, or reserialize either
provided value. This is a boundary guarantee only. How callers acquire or
decode those strings, and the separate `verify_tag` temporary-file path, are
outside this slice; no end-to-end raw-byte transport guarantee is made for
them. The parser's existing signature validation remains authoritative about
signature contents.

Boundary tests mock the verifier process and capture temporary-file bytes,
stdin, and argv. For both allowed-signers and signature inputs, test LF and
CRLF strings, with and without a terminal newline; assert exact UTF-8 bytes for
the two files, unchanged message bytes on stdin, and unchanged namespace and
principal arguments. The tests must not invoke a real key, mint a signature,
or treat the mock as cryptographic verification.

## 5. Acceptance and nonclaims

Parser tests cover no-option rows, bare and quoted single namespaces, the exact
four-namespace value in §1, a mixed-case quoted option name, and a trailing key
comment. Negative tests cover each refusal class in §3, including mixed-case
duplicate and unknown appended options, malformed quoting, and every empty-list
shape. Existing tests for software-key
and placeholder rejection, revision-chain behavior, principal matching,
signature namespaces, and hardware flags remain in force. The verifier-boundary
test in §4 checks exact bytes independently of parser acceptance.

No key, active signer row, `.github/release-signers` content, signature,
workflow, or release policy is changed here. OpenSSH remains the authority for
matching the requested namespace against the bytes it receives. This clarification
repairs the adopted VER31 §9.1 parser/transport contract only. VER31 §13's
proposed PIF-020 gate implementation remains held until its owner adoption;
this work creates no PIF gate, sign-off, authorization, or release evidence.

## 6. Implementation handoff

LV-007a1 implements these syntax and transport requirements in
`code/scripts/release_gate.py` and its focused tests. Its acceptance does not
activate a signer or alter the trust anchor. Changes to `.github/release-signers`,
key material, policy, or workflows are outside the row and require their own
review under VER31 §9.6.
