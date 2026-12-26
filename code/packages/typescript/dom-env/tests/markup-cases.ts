/**
 * Shapes of markup that decide what `innerHTML` takes (CWE-79, CWE-116):
 * what it must refuse, and beside each rule something it must still take.
 */

import { DomError, DomRefusedError, SVG_NAMESPACE } from "../src/index.js";
import { env } from "./support.js";

/** A detached chain of elements, the last being the target. */
export type Context = readonly string[];

/** Set `markup` on the last element of `context`; `null` if refused. */
export function build(context: Context, markup: string): { window: any; target: any; svg: boolean } | null {
  const window = env();
  let parent: any = window.document.body;
  let svg = false;
  for (const name of context) {
    svg ||= name === "svg";
    parent = parent.appendChild(
      svg ? window.document.createElementNS(SVG_NAMESPACE, name) : window.document.createElement(name),
    );
  }
  try {
    parent.innerHTML = markup;
  } catch (error) {
    if (error instanceof DomError || error instanceof DomRefusedError) return null;
    throw error;
  }
  return { window, target: parent, svg };
}

/** Strings a browser would read differently from a naive parser. */
export const HOSTILE: readonly [string, Context, string][] = [
  ["desc/textarea comment", ["div"], '<svg><desc><textarea><!--</textarea><img src="x" onerror="alert(1)">--></textarea></desc></svg>'],
  ["breakout/textarea comment", ["div"], '<svg><b></b><textarea><!--</textarea><img src="x" onerror="alert(1)">--></textarea></svg>'],
  ["script in textarea", ["div"], '<svg><desc><textarea><!--</textarea><script>alert(1)</script>--></textarea></desc></svg>'],
  ["srcdoc in textarea", ["div"], '<svg><desc><textarea><!--</textarea><iframe srcdoc="x"></iframe>--></textarea></desc></svg>'],
  ["desc context", ["svg", "desc"], '<textarea><!--</textarea><img src="x" onerror="alert(1)">--></textarea>'],
  ["title context", ["svg", "title"], '<textarea><!--</textarea><img src="x" onerror="alert(1)">--></textarea>'],
  ["select title script", ["div"], "<select><title><script></title></select>"],
  ["style in svg", ["div"], '<svg><style><img src="x" onerror="alert(1)"></style></svg>'],
  ["math", ["div"], '<math><mtext><table><mglyph><style><img src="x" onerror="alert(1)">'],
  ["foreignObject", ["div"], "<svg><foreignObject><p></p></foreignObject></svg>"],
  ["title child", ["div"], "<svg><title><g></g></title></svg>"],
  ["html in svg", ["div"], "<svg><div></div></svg>"],
  ["svg outside svg", ["div"], "<path></path>"],
  ["form in form", ["div"], "<form><form></form></form>"],
  ["form in a form target", ["form", "div"], "<form></form>"],
  ["a in a", ["div"], "<a><b><a></a></b></a>"],
  ["button in button", ["div"], "<button><button></button></button>"],
  ["block in p", ["div"], "<p><div></div></p>"],
  ["block in a p target", ["p", "span"], "<ul></ul>"],
  ["hr in select in p", ["div"], "<p><select><hr></select></p>"],
  ["heading in heading", ["div"], "<h1><span><h2></h2></span></h1>"],
  ["li in li", ["div"], "<li><div><li></li></div></li>"],
  ["dt in dd", ["div"], "<dd><dt></dt></dd>"],
  ["tr in table", ["div"], "<table><tr></tr></table>"],
  ["text in table", ["div"], "<table>x</table>"],
  ["div in tbody", ["table", "tbody"], "<div></div>"],
  ["td outside row", ["div"], "<td></td>"],
  ["option outside select", ["div"], "<option></option>"],
  ["div in select", ["div"], "<select><div></div></select>"],
  ["text in select", ["select"], "x"],
  ["element in option", ["select"], "<option><b></b></option>"],
  ["optgroup in optgroup", ["select", "optgroup"], "<optgroup></optgroup>"],
  ["second newline", ["div"], "<pre>\n\nx</pre>"],
  ["newline reference", ["div"], "<textarea>&#10;x</textarea>"],
  ["CR reference", ["div"], "a&#13;b"],
  ["image", ["div"], "<image>"],
  ["svg in table", ["div"], "<table><svg></svg></table>"],
  ["svg in select", ["select"], "<svg></svg>"],
  ["desc element", ["div"], "<svg><desc><desc></desc></desc></svg>"],
  ["newline reference in textarea", ["div"], "<textarea>&#x0a;x</textarea>"],
  ["unlisted attribute", ["div"], "<b href='/x'></b>"],
  ["other namespace declaration", ["div"], "<svg xmlns='http://www.w3.org/1999/xhtml'></svg>"],
  ["use elsewhere", ["div"], "<svg><use href='/x.svg#a'/></svg>"],
  ["use elsewhere by xlink", ["div"], "<svg><use xlink:href='https://e/x#a'/></svg>"],
];

/** Negative controls. */
export const ACCEPTED: readonly (readonly [Context, string])[] = [
  [["div"], '<svg><desc>&lt;textarea&gt;<!--x--></desc><title>t</title></svg>'],
  [["svg", "desc"], "&lt;img&gt;"],
  [["div"], "<textarea><!--</textarea>"],
  [["div"], "<select><option>a</option><optgroup label='g'><option>b</option></optgroup><hr></select>"],
  [["div"], '<svg><g><path d="M0"/><use href="#a"></use><use xlink:href="#b"/></g></svg>'],
  [["div"], "<form></form><form></form>"],
  [["div"], "<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink'></svg>"],
  [["form", "div"], "<input form='x'>"],
  [["div"], "<a></a><a><b></b></a><button></button>"],
  [["div"], "<p><span><br><img></span></p><div></div>"],
  [["div"], "<h1></h1><h2><span></span></h2>"],
  [["div"], "<ul><li><ul><li></li></ul></li></ul><dl><dt></dt><dd><dl><dt></dt></dl></dd></dl>"],
  [["div"], "<table> <caption>c</caption><colgroup><col></colgroup><thead></thead><tbody><tr><td>d</td><th></th></tr></tbody></table>"],
  [["table"], "<tbody></tbody>"],
  [["table", "tbody", "tr"], "<td></td>"],
  [["select"], "<option>a</option>"],
  [["select", "option"], "text"],
  [["div"], "<pre>\nx</pre><textarea>\ny</textarea>"],
];
