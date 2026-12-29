# host-text-read

Reads the text of an exact set of files fixed by the composer. There is no path argument.

Contract: [`host-text-read.warrant`](host-text-read.warrant). Design: [VER38](../../VER38-host-capabilities-as-warrant-contracts.md).

**Checked today:** the `v1` part of the file (errors, stand-in operations, pure rules).
**Not checked yet:** the `--|` port declaration, which is proposed syntax (VER38 section 3).
No mirror or adapter exists yet.

## Use

```ts
const sources = reader.narrow(["src/lz77.ts", "src/index.ts"]);
const text = await sources.read("src/lz77.ts");
await sources.read("../secret");            // throws NOT_GRANTED; nothing is resolved
```
