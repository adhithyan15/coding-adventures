# host-entry-list

Lists directories fixed by the composer, with each entry kind. Links are reported, never followed.

Contract: [`host-entry-list.warrant`](host-entry-list.warrant). Design: [VER38](../../VER38-host-capabilities-as-warrant-contracts.md).

**Checked today:** the `v1` part of the file (errors, stand-in operations, pure rules).
**Not checked yet:** the `--|` port declaration, which is proposed syntax (VER38 section 3).
No mirror or adapter exists yet.

## Use

```ts
const entries = await list.list("src");     // [{ name, kind }], order unspecified
const sub = await list.open("src", "util"); // narrower; its only key is "."
await list.open("src", "..");               // throws INVALID_NAME
```
