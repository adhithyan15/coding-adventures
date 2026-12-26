import { assertProperty, describe, expect, fuzzTarget, Gen, it } from "@coding-adventures/test-bootstrap";
import {
  createDomEnvironment,
  DomBudgetError,
  DomError,
  DomRefusedError,
  DomSyntaxError,
  SVG_NAMESPACE,
} from "../src/index.js";
import type { DomEnvBudget } from "../src/index.js";
import { env } from "./support.js";

type Made = ReturnType<typeof env>;

const connect = (window: Made, tag: string): any => window.document.body!.appendChild(window.document.createElement(tag));
const box = (window: Made = env()): any => connect(window, "div");

/** Set `markup` and give back the serialization. */
function round(markup: string, target: any = box()): string {
  target.innerHTML = markup;
  return target.innerHTML;
}

function thrownBy(run: () => void): unknown {
  try {
    run();
  } catch (error) {
    return error;
  }
  return null;
}

describe("innerHTML and outerHTML", () => {
  it("builds and serializes elements, text, attributes and comments", () => {
    const table: [string, string][] = [
      ["", ""],
      ["plain", "plain"],
      ['<p class="a" id=\'b\'>x<b>y</b>z</p>', '<p class="a" id="b">x<b>y</b>z</p>'],
      ["<P CLASS = 'a' >x</p >", '<p class="a">x</p>'],
      ["<br><br/><img src='a.png'><input checked>", '<br><br><img src="a.png"><input checked="">'],
      ["a<!--c-->b<!---->", "a<!--c-->b<!---->"],
      ["&amp;&lt;&gt;&quot;&apos;&nbsp;&#65;&#x41;&#X1F600;", "&amp;&lt;&gt;\"'&nbsp;AA\u{1F600}"],
      ['<a title="&lt;&quot;&amp;>">t</a>', '<a title="&lt;&quot;&amp;&gt;">t</a>'],
      ["a\r\nb\rc", "a\nb\nc"],
      ["<pre>\nx</pre>", "<pre>x</pre>"],
      ["<textarea></p> &lt; <b></textarea>", "<textarea>&lt;/p&gt; &lt; &lt;b&gt;</textarea>"],
      ["<textarea></TEXTAREA>", "<textarea></textarea>"],
      ["<SVG viewBox='0 0 1 1'><rect/><g></g><title>t</title></svg>",
        '<svg viewBox="0 0 1 1"><rect></rect><g></g><title>t</title></svg>'],
      ['<svg/><a href="https://x/?q=javascript:1">k</a>', '<svg></svg><a href="https://x/?q=javascript:1">k</a>'],
    ];
    for (const [markup, expected] of table) expect([markup, round(markup)]).toEqual([markup, expected]);
  });

  it("makes real nodes of the right namespace and class", () => {
    const window = env();
    const target = box(window);
    target.innerHTML = "<svg><path d='m0'/></svg><input type=\"checkbox\" checked><!--n-->";
    const [svg, input, comment] = [...target.childNodes] as any[];
    expect([svg.namespaceURI, svg.firstChild.localName, svg.firstChild.getAttribute("d")]).toEqual([SVG_NAMESPACE, "path", "m0"]);
    expect([input instanceof window.HTMLInputElement, input.checked]).toEqual([true, true]);
    expect([comment instanceof window.Comment, comment.nodeType, comment.nodeName, comment.data, comment.textContent]).toEqual([true, 8, "#comment", "n", "n"]);
    expect(target.textContent).toBe("");
    comment.textContent = "m";
    expect(comment.nodeValue).toBe("m");
    expect(() => comment.appendChild(window.document.createTextNode(""))).toThrow("HierarchyRequestError");
    expect(target.outerHTML).toBe('<div><svg><path d="m0"></path></svg><input type="checkbox" checked=""><!--m--></div>');
  });

  it("parses inside SVG as SVG", () => {
    const window = env();
    const svg = window.document.body!.appendChild(window.document.createElementNS(SVG_NAMESPACE, "svg")) as any;
    svg.innerHTML = "<g/><defs><linearGradient/></defs>";
    expect([svg.firstChild.namespaceURI, svg.lastChild.firstChild.localName]).toEqual([SVG_NAMESPACE, "linearGradient"]);
    svg.firstChild.innerHTML = "<rect></rect>";
    expect(svg.firstChild.firstChild.namespaceURI).toBe(SVG_NAMESPACE);
  });

  it("escapes what was set by other means", () => {
    const window = env();
    const target = box(window);
    target.textContent = "<img src=x onerror=1>&";
    expect(target.innerHTML).toBe("&lt;img src=x onerror=1&gt;&amp;");
    target.setAttribute("title", '"><script>');
    expect(target.outerHTML.startsWith('<div title="&quot;&gt;&lt;script&gt;">')).toBe(true);
    target.innerHTML = "<!--c--><br>";
    target.lastChild.appendChild(window.document.createTextNode("hidden"));
    for (const data of ["-->x", ">x", "->x", "a--!>b", "a-->b-->"]) {
      target.firstChild.data = data;
      const written = target.innerHTML as string;
      const again = box(window);
      again.innerHTML = written;
      expect([data, again.childNodes.length, again.firstChild.nodeType]).toEqual([data, 2, 8]);
    }
  });

  it("adds form controls so that they work", () => {
    const window = env();
    const form = connect(window, "form");
    form.innerHTML =
      '<input type="radio" name="r" checked><input type="radio" name="r" checked><select name="s"><option>a</option><option>b</option></select>';
    const [first, second, select] = [...form.childNodes] as any[];
    expect([first.checked, second.checked, second.form, select.value]).toEqual([false, true, form, "a"]);
    select.innerHTML = "<option>c</option><option selected>d</option>";
    expect(select.value).toBe("d");
    form.innerHTML = "";
    expect([form.firstChild, first.parentNode]).toEqual([null, null]);
    const outside = connect(window, "input");
    outside.setAttribute("form", "late");
    const holder = box(window);
    holder.innerHTML = '<form id="late"></form>';
    expect(outside.form).toBe(holder.firstChild);
    holder.innerHTML = "";
    expect(outside.form).toBe(null);
  });

  it("settles radios that name a form once, however many arrive", () => {
    const cost = (count: number): number => {
      let work = 0;
      const window = createDomEnvironment({ window: {}, meter: { step: (n) => void (work += n) } });
      const target = window.document.body!.appendChild(window.document.createElement("div")) as any;
      for (let i = 0; i < 2000; i++) window.document.body!.appendChild(window.document.createElement("i"));
      // Each in its own form, so all stay checked until they join the document.
      const markup = Array.from({ length: count }, () => '<form><input type="radio" name="r" form="q" checked></form>');
      work = 0;
      target.innerHTML = markup.join("");
      expect([...target.querySelectorAll("input")].filter((input: any) => input.checked).length).toBe(1);
      return work;
    };
    expect(cost(100) > 2000).toBe(true); // the tree is surveyed
    // Once, not once for each: that would be 400 × 2,000 more. (Comparing
    // the radios pairwise while detached costs 80,000.)
    expect(cost(400) < 200_000).toBe(true);
  });

  it("does not re-settle radios for each form built outside a document", () => {
    const cost = (forms: number): number => {
      let work = 0;
      const window = createDomEnvironment({ window: {}, meter: { step: (n) => void (work += n) } });
      const target = window.document.body!.appendChild(window.document.createElement("div")) as any;
      // Each in its own form, so all 100 stay checked while detached.
      const radios = '<form><input type="radio" name="r" form="x" checked></form>'.repeat(100);
      const markup = radios + '<form id="x"></form>'.repeat(forms);
      work = 0;
      target.innerHTML = markup;
      expect([...target.querySelectorAll("input")].filter((input: any) => input.checked).length).toBe(1);
      return work - markup.length;
    };
    // 400 more empty forms must not each look at the 100 radios again.
    expect(cost(401) - cost(1) < 20_000).toBe(true);
  });

  it("settles options once, however many arrive", () => {
    let work = 0;
    const window = createDomEnvironment({ window: {}, meter: { step: (n) => void (work += n) } });
    const select = window.document.body!.appendChild(window.document.createElement("select")) as any;
    work = 0;
    // None can be chosen, so each settling would read them all.
    select.innerHTML = "<option disabled></option>".repeat(2000);
    expect([work > 2000, work < 200_000]).toEqual([true, true]); // once, not 2,000 × 2,000 / 2
  });

  it("settles once the options of a select that markup brings", () => {
    let work = 0;
    const window = createDomEnvironment({ window: {}, meter: { step: (n) => void (work += n) } });
    const target = window.document.body!.appendChild(window.document.createElement("div")) as any;
    work = 0;
    target.innerHTML = `<select>${"<option disabled></option>".repeat(2000)}</select>`;
    expect([work > 2000, work < 200_000]).toEqual([true, true]);
    target.innerHTML =
      "<select><optgroup><option selected>a</option></optgroup><option selected>b</option><option>c</option></select>" +
      "<select><option>d</option></select><select></select>";
    const [first, second, third] = [...target.childNodes] as any[];
    expect([first.value, second.value, third.value]).toEqual(["b", "d", ""]);
    expect([first.firstChild.firstChild.selected, first.childNodes.length]).toEqual([false, 3]);
  });

  it("settles options once, however many leave", () => {
    for (const empty of [(select: any) => (select.innerHTML = ""), (select: any) => (select.textContent = "")]) {
      let work = 0;
      const window = createDomEnvironment({ window: {}, meter: { step: (n) => void (work += n) } });
      const select = window.document.body!.appendChild(window.document.createElement("select")) as any;
      select.innerHTML = "<option disabled></option>".repeat(2000);
      work = 0;
      empty(select);
      expect([select.childNodes.length, work < 200_000]).toEqual([0, true]);
    }
  });

  it("leaves the options that go with the marks they had, and chooses again", () => {
    const window = env();
    const select = connect(window, "select");
    select.innerHTML = "<optgroup><option>a</option><option>b</option></optgroup><option>c</option>";
    const [group, c] = [...select.childNodes] as any[];
    const b = group.lastChild;
    group.textContent = "";
    expect([select.value, b.selected]).toEqual(["c", false]);
    select.innerHTML = "";
    expect([select.value, c.parentNode]).toEqual(["", null]);
    select.innerHTML = "<option>d</option>";
    expect(select.value).toBe("d");
  });

  it("MEDIUM-2: selects the option a browser would, in select and optgroup", () => {
    const window = env();
    const select = connect(window, "select");
    const set = (target: any, markup: string): [string, string] => {
      target.innerHTML = markup;
      const chosen = [...select.querySelectorAll("option")].filter((option: any) => option.selected);
      return [select.value, chosen.map((option: any) => option.value).join()];
    };
    const abc = "<option>a</option><option>b</option><option>c</option>";
    expect(set(select, abc)).toEqual(["a", "a"]);
    expect(set(select, "<option>a</option><option selected>b</option><option>c</option>")).toEqual(["b", "b"]);
    expect(set(select, "<option selected>a</option><option selected>b</option><option>c</option>")).toEqual(["b", "b"]);
    expect(set(select, "<optgroup><option>a</option><option selected>b</option></optgroup><optgroup><option>c</option></optgroup>")).toEqual(["b", "b"]);
    expect(set(select, `<optgroup>${abc}</optgroup>`)).toEqual(["a", "a"]);
    expect(set(select.firstChild, abc)).toEqual(["a", "a"]);
    expect(set(select.firstChild, "<option>d</option><option selected>e</option>")).toEqual(["e", "e"]);
    select.multiple = true;
    expect(set(select, abc)).toEqual(["", ""]);
    expect(set(select, "<option selected>a</option><option selected>b</option>")).toEqual(["a", "a,b"]);
  });

  it("MEDIUM-2: the same in a select that markup brings with it", () => {
    const target = box();
    target.innerHTML = "<select><option>a</option><option selected>b</option><option>c</option></select>";
    expect(target.firstChild.value).toBe("b");
    target.innerHTML = "<select><option>a</option><option>b</option></select>";
    expect(target.firstChild.value).toBe("a");
  });

  it("converts its argument before it looks at anything", () => {
    const window = env();
    const target = box(window);
    target.innerHTML = {
      toString() {
        target.appendChild(window.document.createElement("p"));
        return "<i></i>";
      },
    } as never;
    expect(target.innerHTML).toBe("<i></i>");
    target.innerHTML = null as never;
    expect(target.innerHTML).toBe("");
  });

  it("does not go through members a page redefined", () => {
    const window = env();
    const target = box(window);
    target.innerHTML = "<b>x</b>";
    for (const [name, value] of [["childNodes", []], ["localName", "y"], ["namespaceURI", "z"], ["ownerDocument", null]] as const) {
      Object.defineProperty(target, name, { configurable: true, value });
    }
    const own = window.document; // this test's own instance
    Object.defineProperty(own, "createElementNS", { configurable: true, value: () => null });
    target.innerHTML = target.innerHTML + "<i></i>";
    expect(target.innerHTML).toBe("<b>x</b><i></i>");
  });
});

/** BR05 §6.4: things that would run, load or smuggle. */
const FORBIDDEN = [
  "<script>x</script>", "<SCRIPT></SCRIPT>", "<svg><script/></svg>", "<iframe></iframe>", "<object></object>", "<embed>",
  "<template></template>", "<base>", "<link>", "<meta>", "<style></style>", "<math></math>", "<noscript></noscript>",
  "<html></html>", "<body></body>", "<head></head>", "<xmp></xmp>", "<plaintext>", "<svg><style></style></svg>",
  "<b onclick='x'></b>", "<b ONERROR='x'></b>", "<svg onload='x'></svg>", "<b srcdoc='x'></b>",
  "<a href='javascript:x'></a>", "<a HREF='JavaScript:x'></a>", "<a href=' \t\njavascript:x'></a>",
  "<a href='java\tscr\nipt:x'></a>", "<a href='&#106;avascript:x'></a>", "<a href='&#x6A;&#x61;vascript&#58;x'></a>",
  "<a href='java&#9;script:x'></a>", "<a href='&#1;javascript:x'></a>", "<a href='vbscript:x'></a>",
  "<img src='data:image/png,x'>", "<form action='javascript:x'></form>", "<button formaction='javascript:x'></button>",
  "<a data='data:x'></a>", "<video poster='javascript:x'></video>", "<svg><a xlink:href='javascript:x'></a></svg>", "<IFRAME></IFRAME>", "<Style></Style>", "<svg:rect></svg:rect>",
];

/** Malformed, or HTML a browser would have to repair. */
const MALFORMED = [
  "<b>", "</b>", "<b></i>", "<b><i></b></i>", "<div/>", "</br>", "<br></br>", "a < b", "<", "<>", "< b>", "<1>",
  "<!DOCTYPE html>", "<![CDATA[x]]>", "<?xml?>", "<!x>", "<!--", "<!-->", "<!--->x-->", "<!--a--!>b-->", "<!--a<!--->",
  "<b a=1></b>", "<b a='1></b>", "<b a='1'b='2'></b>", "<b a='1' a='2'></b>", "<b A='1' a='2'></b>", "<b <></b>",
  "<b a=></b>", "<b", "<b ", "<b/ ></b>", "<b \"></b>", "&", "a & b", "&copy;", "&amp", "&#;",
  "&#x;", "&#0;", "&#xD800;", "&#x110000;", "&#128;", "&#99999999999999999;", "&#12a;", "<textarea>", "<textarea></title>",
  "a\0b", "<b></b x>",
];

describe("CWE-79, CWE-83 and CWE-20: what is refused", () => {
  it("throws a typed error, quotes nothing and changes nothing", () => {
    const window = env();
    const target = box(window);
    target.innerHTML = "<i>kept</i>";
    for (const [list, type, name] of [
      [FORBIDDEN, DomRefusedError, "DomRefusedError"],
      [MALFORMED, DomSyntaxError, "SyntaxError"],
    ] as const) {
      for (const markup of list) {
        const error = thrownBy(() => (target.innerHTML = `<p>ok</p>${markup}`)) as Error;
        expect([markup, error instanceof type, error.name]).toEqual([markup, true, name === "SyntaxError" ? name : error.name]);
        expect(error.message.includes("javascript")).toBe(false);
        expect([markup, target.innerHTML]).toEqual([markup, "<i>kept</i>"]);
      }
    }
  });

  it("gives no children to elements whose content is not markup", () => {
    const window = env();
    for (const tag of ["style", "iframe", "textarea", "title", "input", "br", "meta", "object", "head", "html", "x-y"]) {
      const target = connect(window, tag);
      expect([tag, thrownBy(() => (target.innerHTML = "x")) instanceof DomRefusedError]).toEqual([tag, true]);
      target.innerHTML = "";
    }
    for (const tag of ["body"]) {
      const target = window.document.createElement(tag);
      target.innerHTML = "x";
      expect(target.innerHTML).toBe("x");
    }
    // In SVG too, only the listed elements take markup.
    for (const name of ["style", "foreignObject", "script2", "image"]) {
      const target = window.document.createElementNS(SVG_NAMESPACE, name) as any;
      expect([name, thrownBy(() => (target.innerHTML = "x")) instanceof DomRefusedError]).toEqual([name, true]);
      target.innerHTML = "";
    }
  });
});

describe("CWE-400, CWE-674 and CWE-770: limits (with negative controls)", () => {
  const limits: [keyof DomEnvBudget, number, string, string][] = [
    ["maxMarkupBytes", 8, "éééé", "éééé1"],
    ["maxMarkupBytes", 8, "12345678", "123456789"],
    ["maxNodes", 7, "<b></b><b></b><b></b><b></b><b></b><b></b>", "<b></b><b></b><b></b><b></b><b></b><b></b><b></b><b></b>"],
    ["maxDepth", 5, "<b><b><b><b></b></b></b></b>", "<b><b><b><b><b></b></b></b></b></b>"],
    ["maxAttributesPerElement", 2, "<b data-a data-b></b>", "<b data-a data-b data-c></b>"],
    ["maxNameBytes", 8, "<b data-abc></b>", "<b data-abcd></b>"],
    ["maxValueBytes", 4, "<b id='1234'></b>", "<b id='12345'></b>"],
    ["maxTextBytes", 4, "1234", "12345"],
    ["maxMarkupFormReferences", 2, "<input form='a'><input FORM='a'>", "<input form='a'><input form='a'><input form>"],
    ["maxTreeBytes", 8, "12345678", "1234<!--56789-->"],
  ];

  it("allows each limit and refuses one past it, changing nothing", () => {
    for (const [limit, max, fits, over] of limits) {
      const window = env({ [limit]: max });
      // Detached, so that the counts are the fragment's and the target's alone.
      const target = window.document.createElement("div") as any;
      target.innerHTML = fits;
      const before = target.innerHTML;
      const error = thrownBy(() => (target.innerHTML = over)) as DomBudgetError;
      expect([limit, over, error?.limit]).toEqual([limit, over, limit]);
      expect(target.innerHTML).toBe(before);
    }
  });

  it("refuses past a count before reading further", () => {
    // The unfinished `<` would be a SyntaxError if the parser got that far.
    for (const [limit, max, markup] of [
      ["maxNodes", 7, `${"<b></b>".repeat(8)}<`],
      ["maxAttributesPerElement", 2, "<b data-a data-b data-c></b><"],
    ] as const) {
      const target = box(env({ [limit]: max }));
      expect([limit, (thrownBy(() => (target.innerHTML = markup)) as DomBudgetError).limit]).toEqual([limit, limit]);
    }
  });

  it("counts what the rest of the tree already holds", () => {
    const window = env({ maxNodes: 8, maxTreeBytes: 20 });
    const target = box(window);
    target.innerHTML = "<b></b><b></b>";
    connect(window, "p");
    expect(() => (target.innerHTML = "<b></b><b></b><b></b>")).toThrow("maxNodes");
    target.innerHTML = "<b></b><b></b>"; // what it replaces is not counted
    target.setAttribute("title", "123456789");
    target.nextSibling.setAttribute("id", "ab");
    expect(() => (target.innerHTML = "123")).toThrow("maxTreeBytes");
    target.innerHTML = "12";
  });

  it("counts the depth of where it is going", () => {
    // The parser counts from the target; a `<br>` in text does not nest, and
    // what is parsed must still fit under the target's own ancestors.
    const window = env({ maxDepth: 6 });
    const target = box(window); // document, html, body, div: depth 4
    target.innerHTML = "<b><b></b></b>";
    expect(() => (target.innerHTML = "<b><b><b></b></b></b>")).toThrow("maxDepth");
    expect(() => (target.innerHTML = "<b><b>t</b></b>")).toThrow("maxDepth");
    expect(target.innerHTML).toBe("<b><b></b></b>");
  });

  it("counts the options a select would hold", () => {
    const window = env({ maxOptionsPerSelect: 2 });
    const select = connect(window, "select");
    select.innerHTML = "<optgroup><option></option></optgroup><option></option>";
    expect(() => (select.innerHTML = "<option></option>".repeat(3))).toThrow("maxOptionsPerSelect");
    const group = select.firstChild;
    expect(() => (group.innerHTML = "<option></option>".repeat(2))).toThrow("maxOptionsPerSelect");
    group.innerHTML = "<option></option>";
  });

  it("bounds the serialization", () => {
    const window = env({ maxTextOutputBytes: 16 });
    const target = box(window);
    target.textContent = "<<<<";
    expect(target.innerHTML.length).toBe(16);
    target.textContent = "<<<<<";
    expect(() => target.innerHTML).toThrow("maxTextOutputBytes");
  });

  it("handles a tree at the depth limit without recursion", () => {
    const window = env({ maxDepth: 4_000 });
    const target = box(window);
    const markup = "<i>".repeat(3_000) + "</i>".repeat(3_000);
    target.innerHTML = markup;
    expect(target.innerHTML === markup).toBe(true);
  });

  it("refuses a spent task before building, and charges the task's work", () => {
    const window = env({ maxWorkPerTask: 3000 });
    const target = box(window);
    const button = connect(window, "p");
    let done = 0;
    let thrown: unknown = null;
    button.addEventListener("click", () => {
      thrown = thrownBy(() => {
        for (; done < 1000; done++) target.innerHTML = "<input><b>text</b>".repeat(5);
      });
    });
    button.click();
    expect([(thrown as DomBudgetError).limit, done < 30]).toEqual(["maxWorkPerTask", true]);
    expect(target.childNodes.length).toBe(10); // never half replaced
  });

  it("cannot be changed from inside the meter", () => {
    let inside: (() => void) | null = null;
    const window = createDomEnvironment({ window: {}, meter: { step: () => inside?.() } });
    const target = window.document.body! as any;
    let thrown: unknown;
    inside = () => {
      inside = null;
      thrown = thrownBy(() => (target.innerHTML = "x"));
    };
    target.innerHTML = "<b></b>";
    expect(thrown instanceof DomRefusedError).toBe(true);
    expect(target.innerHTML).toBe("<b></b>");
  });
});

describe("CWE-116: what is serialized parses back the same", () => {
  it("round-trips generated trees", () => {
    const texts = ["a", "<", ">", "&", '"', "'", "\u00a0", " ", "\n", "&amp;", "</p>", "<!--", "é"];
    const window = env();
    assertProperty(
      Gen.bytes(1, 60),
      (bytes) => {
        let at = 0;
        const next = (n: number): number => (bytes[at++] ?? 0) % n;
        const text = (): string => Array.from({ length: next(4) }, () => texts[next(texts.length)]).join("");
        const target = box(window);
        const open: any[] = [target];
        while (at < bytes.length) {
          const parent = open[open.length - 1];
          const kind = next(4);
          if (kind === 0 && open.length > 1) open.pop();
          else if (kind === 1) parent.appendChild(window.document.createTextNode(text() + "x"));
          else if (kind === 2) {
            const child = window.document.createElement(["b", "i", "span"][next(3)]);
            child.setAttribute(["title", "data-x"][next(2)], text());
            open.push(parent.appendChild(child));
          } else if (parent.lastChild?.nodeType !== 3) parent.appendChild(window.document.createTextNode("y"));
        }
        const written = target.innerHTML as string;
        const again = box(window);
        again.innerHTML = written;
        const same = again.innerHTML === written && again.textContent === target.textContent;
        window.document.body!.textContent = "";
        return same;
      },
      { numTests: 500, seed: 0x4a2bn },
    );
  });
});

describe("fuzz: bytes as markup", () => {
  it("gives a tree that round-trips and holds nothing forbidden, or a typed error", () => {
    const pieces = [
      "<", ">", "/", "=", " ", "'", '"', "&", ";", "#", "!", "-", "a", "b", "svg", "script", "on", "href", "javascript:",
      "textarea", "pre", "br", "amp", "x", "1", "\n", "\t", "<!--", "-->", "</", "foreignObject", ":",
    ];
    const seeds = [
      "<a href='x'>y</a>", "<svg><a/></svg>", "<!--c-->", "<textarea>&amp;</textarea>", "&#x41;",
    ].map((s) => new TextEncoder().encode(s));
    const window = env();
    const target = box(window);
    const decoder = new TextDecoder();
    let accepted = 0;
    const run = (markup: string): boolean => {
      try {
        target.innerHTML = markup;
      } catch (error) {
        if (error instanceof DomError || error instanceof DomBudgetError || error instanceof DomRefusedError) return true;
        throw error;
      }
      accepted++;
      for (const element of target.querySelectorAll("*")) {
        if (element.localName === "script") return false;
        for (const { name, value } of element.attributes) {
          if (name.toLowerCase().startsWith("on")) return false;
          if (name === "href" && value.replace(/[\u0000- ]/g, "").toLowerCase().startsWith("javascript:")) return false;
        }
      }
      return true;
    };
    for (const make of [(bytes: Uint8Array) => decoder.decode(bytes), (bytes: Uint8Array) => [...bytes].map((b) => pieces[b % pieces.length]).join("")]) {
      const report = fuzzTarget(seeds, { maxIterations: 4000, seed: 0x6a1n, maxInputLen: 40 }, (bytes) => {
        try {
          return run(make(bytes)) ? { status: "pass" } : { status: "crash", kind: "forbidden", frames: [] };
        } catch (error) {
          return { status: "crash", kind: (error as Error).name, frames: [] };
        }
      });
      expect(report.crashes).toEqual([]);
    }
    expect(accepted > 100).toBe(true);
  });
});
