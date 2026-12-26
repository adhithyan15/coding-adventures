/**
 * A strict XML 1.0 well-formedness checker, just large enough to judge what
 * `renderToSvgString` emits.
 *
 * Why write one: the package has no runtime dependencies and its tests take
 * none either, and the property tests need an independent judge. A judge that
 * shares code with the renderer (its escapers, say) would agree with every
 * bug in them. This one is written from the XML 1.0 grammar instead:
 *
 *   document  ::= element                   (one root, nothing after it)
 *   element   ::= '<' Name Attribute* '/>' | '<' Name Attribute* '>' content '</' Name '>'
 *   Attribute ::= Name '=' '"' (char except < & " | Reference)* '"'
 *   content   ::= (CharData | element | Reference)*
 *   Reference ::= '&' ('amp' | 'lt' | 'gt' | 'quot' | 'apos') ';' | '&#' digits ';' | '&#x' hex ';'
 *   Char      ::= #x9 | #xA | #xD | [#x20-#xD7FF] | [#xE000-#xFFFD] | [#x10000-#x10FFFF]
 *
 * The renderer emits no comments, CDATA, processing instructions or DOCTYPE,
 * so meeting one is itself a failure. Single-quoted attributes are refused
 * for the same reason: the renderer never writes them.
 *
 * The checker also DECODES what it reads, the way a conforming parser would,
 * so a property test can ask "does the text I put in come back out?". That
 * includes attribute-value normalization (XML 1.0 section 3.3.3): a literal
 * tab, newline or carriage return inside an attribute reads back as a space.
 * A renderer that wants those characters to survive must write them as
 * character references, and the round-trip test holds it to that.
 */

export interface XmlElement {
  readonly name: string;
  readonly attributes: ReadonlyMap<string, string>;
  readonly children: readonly (XmlElement | string)[];
}

export class XmlError extends Error {}

const NAME = /^[A-Za-z_:][A-Za-z0-9_:.-]*/;

/** Whether `code` is an XML 1.0 `Char`. */
export function isXmlChar(code: number): boolean {
  return (
    code === 0x9 ||
    code === 0xa ||
    code === 0xd ||
    (code >= 0x20 && code <= 0xd7ff) ||
    (code >= 0xe000 && code <= 0xfffd) ||
    (code >= 0x10000 && code <= 0x10ffff)
  );
}

/** Parse `text` as one XML element, or throw `XmlError` saying where it failed. */
export function parseXml(text: string): XmlElement {
  // Every code point must be a Char, wherever it appears. Iterating the
  // string (not its UTF-16 units) makes a lone surrogate show up as itself.
  let offset = 0;
  for (const char of text) {
    const code = char.codePointAt(0)!;
    if (!isXmlChar(code)) throw new XmlError(`U+${code.toString(16).toUpperCase()} at ${offset} is not an XML character`);
    offset += char.length;
  }
  let at = 0;

  const fail = (why: string): never => {
    throw new XmlError(`${why} at ${at}: ${JSON.stringify(text.slice(at, at + 40))}`);
  };

  const reference = (): string => {
    // `at` is on '&'.
    const end = text.indexOf(";", at);
    if (end < 0) fail("unterminated reference");
    const body = text.slice(at + 1, end);
    let value: string;
    if (body === "amp") value = "&";
    else if (body === "lt") value = "<";
    else if (body === "gt") value = ">";
    else if (body === "quot") value = '"';
    else if (body === "apos") value = "'";
    else if (/^#[0-9]+$/.test(body) || /^#x[0-9A-Fa-f]+$/.test(body)) {
      const code = body[1] === "x" ? Number.parseInt(body.slice(2), 16) : Number.parseInt(body.slice(1), 10);
      // A character reference must name a Char too (well-formedness
      // constraint "Legal Character"): `&#0;` is as illegal as a raw NUL.
      if (!isXmlChar(code)) fail(`reference to U+${code.toString(16).toUpperCase()}, which is not an XML character`);
      value = String.fromCodePoint(code);
    } else {
      value = fail(`unknown entity &${body};`);
    }
    at = end + 1;
    return value;
  };

  const name = (): string => {
    const match = NAME.exec(text.slice(at));
    if (match === null) fail("expected a name");
    at += match![0].length;
    return match![0];
  };

  const space = (): boolean => {
    const start = at;
    while (at < text.length && " \t\r\n".includes(text[at]!)) at++;
    return at > start;
  };

  const attributeValue = (): string => {
    if (text[at] !== '"') fail("expected a double-quoted attribute value");
    at++;
    let value = "";
    for (;;) {
      if (at >= text.length) fail("unterminated attribute value");
      const char = text[at]!;
      if (char === '"') break;
      if (char === "<") fail("'<' inside an attribute value");
      if (char === "&") {
        value += reference();
        continue;
      }
      // Attribute-value normalization: literal whitespace reads as a space.
      value += char === "\t" || char === "\n" || char === "\r" ? " " : char;
      at++;
    }
    at++;
    return value;
  };

  const element = (): XmlElement => {
    if (text[at] !== "<") fail("expected '<'");
    at++;
    const tag = name();
    const attributes = new Map<string, string>();
    for (;;) {
      const spaced = space();
      if (text.startsWith("/>", at)) {
        at += 2;
        return { name: tag, attributes, children: [] };
      }
      if (text[at] === ">") {
        at++;
        break;
      }
      if (!spaced) fail("attributes must be separated by white space");
      const key = name();
      if (attributes.has(key)) fail(`duplicate attribute ${key}`);
      if (text[at] !== "=") fail("expected '='");
      at++;
      attributes.set(key, attributeValue());
    }
    const children: (XmlElement | string)[] = [];
    let data = "";
    for (;;) {
      if (at >= text.length) fail(`unclosed <${tag}>`);
      if (text.startsWith("</", at)) {
        at += 2;
        const closing = name();
        if (closing !== tag) fail(`</${closing}> closes <${tag}>`);
        space();
        if (text[at] !== ">") fail("expected '>'");
        at++;
        if (data !== "") children.push(data);
        return { name: tag, attributes, children };
      }
      if (text.startsWith("<!", at) || text.startsWith("<?", at)) fail("comment, CDATA, DOCTYPE or PI");
      if (text[at] === "<") {
        if (data !== "") children.push(data);
        data = "";
        children.push(element());
        continue;
      }
      if (text[at] === "&") {
        data += reference();
        continue;
      }
      // `]]>` is forbidden in character data, even though `>` alone is fine.
      if (text.startsWith("]]>", at)) fail("']]>' in character data");
      // A parser hands an application `\n` for every `\r\n` or lone `\r`
      // (XML 1.0 section 2.11). Literal carriage returns cannot survive.
      if (text[at] === "\r") {
        data += "\n";
        at += text[at + 1] === "\n" ? 2 : 1;
        continue;
      }
      data += text[at];
      at++;
    }
  };

  const root = element();
  if (at !== text.length) fail("content after the root element");
  return root;
}

/** Every element in document order, root first. */
export function* elements(root: XmlElement): Generator<XmlElement> {
  yield root;
  for (const child of root.children) if (typeof child !== "string") yield* elements(child);
}

/** The concatenated character data directly inside `element`. */
export function textOf(element: XmlElement): string {
  return element.children.filter((child): child is string => typeof child === "string").join("");
}
