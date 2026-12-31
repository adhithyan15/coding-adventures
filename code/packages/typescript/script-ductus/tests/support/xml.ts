// ---------------------------------------------------------------------------
// A strict XML reader for the SVG the serialiser writes
// ---------------------------------------------------------------------------
//
// `svgMarkup` builds text by hand, so the honest test of it is to read the text
// back and see what a parser finds: a string comparison would pass on markup no
// browser accepts. This reader covers the part of XML 1.0 the serialiser can
// produce -- one root element, attributes, text and the predefined or numeric
// entities -- and THROWS on anything else, including comments, CDATA, DOCTYPE
// and processing instructions. Being narrower than XML is safe here: it can
// fail a good document, but it does not pass a broken one.
// `tests/xml-support.test.ts` shows each rule rejecting a bad input.
// ---------------------------------------------------------------------------

export interface XmlElement {
  readonly name: string;
  readonly attributes: ReadonlyMap<string, string>;
  readonly children: readonly XmlElement[];
}

const NAME_START = "A-Za-z_:\\u00C0-\\u00D6\\u00D8-\\u00F6\\u00F8-\\u02FF\\u0370-\\u037D\\u037F-\\u1FFF\\u200C-\\u200D\\u2070-\\u218F\\u2C00-\\u2FEF\\u3001-\\uD7FF\\uF900-\\uFDCF\\uFDF0-\\uFFFD";
const NAME = new RegExp(`[${NAME_START}][${NAME_START}\\-.0-9\\u00B7\\u0300-\\u036F\\u203F-\\u2040]*`, "y");
const ILLEGAL_CHAR = /[^\t\n\r\u0020-\uD7FF\uE000-\uFFFD\u{10000}-\u{10FFFF}]/u;
const ENTITIES: ReadonlyMap<string, string> = new Map([
  ["lt", "<"],
  ["gt", ">"],
  ["amp", "&"],
  ["quot", '"'],
  ["apos", "'"],
]);

export function parseXml(source: string): XmlElement {
  let at = 0;
  const fail = (why: string): never => {
    throw new Error(`malformed XML at offset ${at}: ${why}`);
  };
  const space = (): boolean => {
    const from = at;
    while (" \t\r\n".includes(source[at] ?? "?")) at += 1;
    return at > from;
  };
  const eat = (literal: string): boolean => {
    if (!source.startsWith(literal, at)) return false;
    at += literal.length;
    return true;
  };
  const name = (): string => {
    NAME.lastIndex = at;
    const found = NAME.exec(source)?.[0] ?? fail("expected a name");
    at += found.length;
    return found;
  };
  const decode = (raw: string): string => {
    if (raw.includes("<")) fail("a raw '<'");
    return raw.replace(/&([^&;]*)(;?)/g, (_all, body: string, end: string) => {
      if (end === "") fail("a bare '&'");
      const named = ENTITIES.get(body);
      if (named !== undefined) return named;
      const numeric = /^#(?:x([0-9a-fA-F]+)|([0-9]+))$/.exec(body);
      if (numeric === null) return fail(`unknown entity &${body};`);
      const code = parseInt(numeric[1] ?? numeric[2]!, numeric[1] ? 16 : 10);
      const char = code <= 0x10ffff ? String.fromCodePoint(code) : "\0";
      return ILLEGAL_CHAR.test(char) ? fail("an illegal character") : char;
    });
  };

  // `inherited` holds the namespace prefixes declared by the ancestors.
  const element = (inherited: ReadonlySet<string>, depth: number): XmlElement => {
    if (depth > 64) fail("nested too deeply");
    if (!eat("<")) fail("expected '<'");
    const tag = name();
    const attributes = new Map<string, string>();
    let selfClosed = false;
    for (;;) {
      const separated = space();
      if (eat("/>")) {
        selfClosed = true;
        break;
      }
      if (eat(">")) break;
      if (!separated) fail("expected white space, '>' or '/>'");
      const key = name();
      if (attributes.has(key)) fail(`attribute ${key} twice`);
      space();
      if (!eat("=")) fail("expected '='");
      space();
      const quote = source[at] ?? "";
      if (quote !== '"' && quote !== "'") fail("an unquoted value");
      const end = source.indexOf(quote, at + 1);
      if (end < 0) fail("an unterminated value");
      attributes.set(key, decode(source.slice(at + 1, end)));
      at = end + 1;
    }
    const prefixes = new Set(inherited);
    for (const key of attributes.keys()) {
      if (key.startsWith("xmlns:")) prefixes.add(key.slice(6));
    }
    for (const qualified of [tag, ...attributes.keys()]) {
      const colon = qualified.indexOf(":");
      if (colon >= 0 && !prefixes.has(qualified.slice(0, colon))) {
        fail(`undeclared prefix in ${qualified}`);
      }
    }
    const children: XmlElement[] = [];
    while (!selfClosed) {
      if (eat("</")) {
        if (name() !== tag) fail(`mismatched end tag for <${tag}>`);
        space();
        if (!eat(">")) fail("expected '>'");
        break;
      }
      if (source[at] === "<") {
        children.push(element(prefixes, depth + 1));
        continue;
      }
      const next = source.indexOf("<", at);
      if (next < 0) fail(`<${tag}> is never closed`);
      const text = source.slice(at, next);
      if (text.includes("]]>")) fail("']]>' in text");
      decode(text);
      at = next;
    }
    return { name: tag, attributes, children };
  };

  if (ILLEGAL_CHAR.test(source)) fail("an illegal character");
  space();
  const root = element(new Set(["xml", "xmlns"]), 0);
  space();
  if (at !== source.length) fail("content after the root element");
  return root;
}

/** Every element called `name`, the root included. */
export function elementsNamed(root: XmlElement, name: string): XmlElement[] {
  const found = root.name === name ? [root] : [];
  for (const child of root.children) found.push(...elementsNamed(child, name));
  return found;
}
