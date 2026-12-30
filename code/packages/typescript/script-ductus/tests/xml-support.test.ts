// The XML reader in support/xml.ts is what proves the serialiser's escaping, so
// it needs its own proof: that it reads good markup and refuses broken markup.
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { elementsNamed, parseXml } from "./support/xml.ts";

describe("the test suite's XML reader", () => {
  it("reads elements, attributes, entities and text", () => {
    const root = parseXml(
      `<svg a="&lt;&#65;&#x42;&quot;" b='1'><g><path d="M0"/></g><text>x &amp; y</text></svg>`,
    );
    expect(root.name).toBe("svg");
    expect(root.attributes.get("a")).toBe('<AB"');
    expect(root.attributes.get("b")).toBe("1");
    expect(elementsNamed(root, "path")).toHaveLength(1);
    expect(elementsNamed(root, "script")).toEqual([]);
  });

  it("sees a script element that was not escaped", () => {
    const root = parseXml(`<svg><text a=""><script>x</script></text></svg>`);
    expect(elementsNamed(root, "script")).toHaveLength(1);
  });

  it.each([
    "",
    "<svg>",
    "<svg></g>",
    "<svg/><svg/>",
    "<svg/>trailing",
    `<svg a="<"/>`,
    `<svg a="&"/>`,
    `<svg a="&nbsp;"/>`,
    `<svg a="1" a="2"/>`,
    `<svg a="1"b="2"/>`,
    `<svg a=1/>`,
    `<svg a="1/>`,
    `<svg a=""><"/></svg>`,
    `<svg x" onload="1"/>`,
    "<svg>a & b</svg>",
    "<svg>]]></svg>",
    "<svg>\u0001</svg>",
    "<svg>&#1;</svg>",
    `<svg xlink:href="#a"/>`,
    "<!DOCTYPE svg><svg/>",
    "<svg><!-- c --></svg>",
    `${"<g>".repeat(70)}${"</g>".repeat(70)}`,
  ])("refuses %j", (bad) => {
    expect(() => parseXml(bad)).toThrow(/malformed XML/);
  });
});
