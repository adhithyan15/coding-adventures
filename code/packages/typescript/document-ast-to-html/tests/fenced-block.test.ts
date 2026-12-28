import { expect, it } from "@coding-adventures/test-bootstrap";
import { toHtml } from "../src/index.js";
import { renderHighlightedCode } from "../src/index.js";
import type { DocumentNode, FencedBlockNode } from "@coding-adventures/document-ast";
const doc = (node: FencedBlockNode): DocumentNode => ({type:"document",children:[node]});
const HTML_ENTITIES: Record<string, string> = {
  "&lt;": "<",
  "&gt;": ">",
  "&amp;": "&",
  "&quot;": '"',
  "&#13;": "\r",
};
function decodeSyntaxSpanText(html: string): string {
  return html
    .replace(/<span class="syntax-[a-z]+">|<\/span>/g, "")
    .replace(/&(?:lt|gt|amp|quot|#13);/g, (entity) => HTML_ENTITIES[entity] ?? entity);
}
it("renders independent literal fences without interpolating info", () => {
  for (const info of ["typescript linenos", "typescript theme=dark"]) {
    expect(toHtml(doc({type:"fenced_block",name:"typescript",info,value:"<script>&x</script>\n"}))).toBe('<pre><code class="language-typescript">&lt;script&gt;&amp;x&lt;/script&gt;\n</code></pre>\n');
  }
  expect(toHtml(doc({type:"fenced_block",name:null,info:null,value:""}))).toBe("<pre><code></code></pre>\n");
});
it("escapes the language attribute independently", () => {
  expect(toHtml(doc({type:"fenced_block",name:'x"<&',info:'ignored <script>',value:"<&\n"}))).toBe('<pre><code class="language-x&quot;&lt;&amp;">&lt;&amp;\n</code></pre>\n');
});
it("opt-in focusableCodeBlocks makes scrollable code keyboard reachable and named", () => {
  const attrs = ' tabindex="0" role="region" aria-label="Code sample, scrolls horizontally"';
  expect(toHtml(doc({type:"fenced_block",name:"ts",info:null,value:"x\n"}), { focusableCodeBlocks: true }))
    .toBe(`<pre${attrs}><code class="language-ts">x\n</code></pre>\n`);
  expect(toHtml(doc({type:"fenced_block",name:null,info:null,value:"x\n"}), { focusableCodeBlocks: true }))
    .toBe(`<pre${attrs}><code>x\n</code></pre>\n`);
});
it("serializes only exact closed-token annotations and preserves source text", () => {
  const source = "const rocket = \"🚀<&\";\r\n";
  const spans = [
    { type: "keyword" as const, value: "const" }, { type: "plain" as const, value: " rocket = " },
    { type: "string" as const, value: "\"🚀<&\"" }, { type: "punctuation" as const, value: ";" },
    { type: "plain" as const, value: "\r\n" },
  ];
  const html = toHtml({ type: "document", children: [{ type: "fenced_block", name: "ts", info: null, value: source, highlighted: spans }] });
  expect(html).toContain('<span class="syntax-keyword">const</span>');
  expect(html).toContain('<span class="syntax-string">&quot;🚀&lt;&amp;&quot;</span>');
  const codeText = html.match(/<code[^>]*>([\s\S]*?)<\/code>/)?.[1] ?? "";
  expect(decodeSyntaxSpanText(codeText)).toBe(source);
  expect(decodeSyntaxSpanText("&amp;lt;")).toBe("&lt;");
  expect(new TextDecoder().decode(new TextEncoder().encode("🚀"))).toBe("🚀");
});
it("fails closed for mismatched, split-surrogate, hostile-class, and over-count annotations", () => {
  const source = "🚀<script>";
  const invalid: unknown[] = [
    null,
    [undefined, { type: "plain", value: source }],
    [{ type: "keyword", value: "" }],
    [{ type: "unknown", value: source }],
    [{ type: "keyword", value: "<script>" }],
    [{ type: "plain", value: "🚀" }],
    [{ type: "plain", value: `${source}x` }],
    [{ type: "keyword", value: "\uD83D" }, { type: "string", value: "\uDE80<script>" }],
    [{ type: "x\"><script>", value: source }],
    [{ get type() { throw new Error("hostile annotation"); }, value: source }],
    Array.from({ length: 32_769 }, () => ({ type: "plain", value: "x" })),
  ];
  for (const highlighted of invalid) {
    const html = toHtml({ type: "document", children: [{ type: "code_block", language: null, value: source, highlighted: highlighted as never }] });
    expect(html).toBe(`<pre><code>${source.replaceAll("<", "&lt;").replaceAll(">", "&gt;")}</code></pre>\n`);
  }
});
it("reconstructs seeded HTML text content for valid span boundaries", () => {
  let state = 0x21010;
  for (let index = 0; index < 96; index++) {
    state ^= state << 13; state ^= state >>> 17; state ^= state << 5;
    const source = `🚀 <tag attr="${state}">&\r\n`;
    const spans = [
      { type: "string" as const, value: "🚀 " },
      { type: "identifier" as const, value: `<tag attr="${state}">` },
      { type: "operator" as const, value: "&\r\n" },
    ];
    const rendered = renderHighlightedCode(source, spans);
    const text = decodeSyntaxSpanText(rendered);
    expect(text).toBe(source);
    expect(new TextDecoder().decode(new TextEncoder().encode(text))).toBe(source);
  }
});
it("snapshots stateful span properties before class checks and HTML emission", () => {
  const source = "🚀<script>x</script>";
  let typeReads = 0;
  let valueReads = 0;
  const stateful = new Proxy({ type: "keyword", value: source }, {
    get(target, property) {
      if (property === "type") return ++typeReads === 1 ? target.type : 'script" onclick="alert(1)';
      if (property === "value") return ++valueReads === 1 ? target.value : '<img src=x onerror=alert(1)>';
      return Reflect.get(target, property);
    },
  });
  expect(renderHighlightedCode(source, [stateful])).toBe('<span class="syntax-keyword">🚀&lt;script&gt;x&lt;/script&gt;</span>');
  expect(typeReads).toBe(1);
  expect(valueReads).toBe(1);
});
it("does not invoke a custom annotation array iterator", () => {
  const source = "<script>x</script>";
  const spans = Object.assign([{ type: "keyword", value: source }], {
    [Symbol.iterator]: function* () { yield { type: 'x" onclick="alert(1)', value: source }; },
  });
  expect(renderHighlightedCode(source, spans)).toBe('<span class="syntax-keyword">&lt;script&gt;x&lt;/script&gt;</span>');
});
it("snapshots the annotation array length before bounded indexed traversal", () => {
  const source = "x";
  let lengthReads = 0;
  const spans = new Proxy([{ type: "keyword", value: source }], {
    get(target, property, receiver) {
      if (property === "length") return ++lengthReads === 1 ? target.length : 32_769;
      return Reflect.get(target, property, receiver);
    },
  });
  expect(renderHighlightedCode(source, spans)).toBe('<span class="syntax-keyword">x</span>');
  expect(lengthReads).toBe(1);
});
