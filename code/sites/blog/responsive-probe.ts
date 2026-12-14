/**
 * The in-page half of the PF02a responsive geometry gate.
 *
 * `probe` runs inside the page under audit (JavaScript disabled for the page's
 * own scripts; the audit evaluates this function through the DevTools protocol)
 * and measures what a reader at the current viewport would experience.  It
 * returns plain data.
 *
 * CONSTRAINT - self-contained.  The function is shipped to the browser as
 * *source text* (`probe.toString()`), so it may reference only the DOM and its
 * own parameters, never an import or a module-level constant.  Everything it
 * needs is declared inside it.  (The audit also defines a `__name` shim around
 * it because TypeScript tooling sometimes injects that helper into function
 * bodies.)
 *
 * What it checks, and how, in plain terms:
 *
 *   page-overflow     does the document scroll sideways at all?  Then explain it:
 *                     name the elements or text runs that stick out, so the
 *                     report says WHAT to fix, not only that something is wrong.
 *   uncontained       an element, or a run of text (think: a long URL inside a
 *                     paragraph that fits), reaches past the viewport edge and
 *                     nothing between it and the page scrolls or clips it.
 *   clipped           content reaches past an ancestor with overflow hidden/clip,
 *                     so the part outside is simply unreachable.
 *   scroll-region-... a box that scrolls sideways (code, tables) is allowed by
 *                     PF02, but only when a keyboard user can focus it and
 *                     assistive tech can name it.
 *   small-text        text whose RENDERED size is under 12px (16px for a
 *                     diagram figure caption), after applying ancestor scale
 *                     and CSS `zoom`.
 *   document-level    viewport meta, disabled zoom, stylesheets that did not load.
 *   image-distorted   an <img> whose box has a different aspect ratio than the
 *                     picture, with no object-fit to crop/contain it.
 *
 * Deliberate exemptions (each is a documented false-positive source, not a
 * loophole): skip links that sit wholly off-screen left/above until focused;
 * elements that are not rendered (display:none, visibility:hidden, the
 * 1-pixel clipped "visually hidden" idiom); text truncated on purpose with
 * `text-overflow: ellipsis`.
 */

export interface ProbeOptions {
  /** Smallest acceptable rendered font size in CSS px. */
  readonly minFont: number;
  /** Run the width-independent document checks (do this at one width only). */
  readonly documentChecks: boolean;
  /** Maximum details sent back per kind (counts stay exact). */
  readonly maxDetailsPerKind: number;
}

export interface ProbeOutput {
  readonly findings: Record<string, string | number | boolean>[];
  readonly counts: Record<string, number>;
}

export function probe(opts: ProbeOptions): ProbeOutput {
  const TOLERANCE = 1; // sub-pixel rounding must not produce findings
  const html = document.documentElement;
  const body = document.body;
  const viewportWidth = html.clientWidth;

  const findings: Record<string, string | number | boolean>[] = [];
  const counts: Record<string, number> = {};
  const sent: Record<string, number> = {};
  const add = (kind: string, detail: Record<string, string | number | boolean | undefined>): void => {
    counts[kind] = (counts[kind] ?? 0) + 1;
    if ((sent[kind] ?? 0) >= opts.maxDetailsPerKind) return;
    sent[kind] = (sent[kind] ?? 0) + 1;
    const out: Record<string, string | number | boolean> = { kind };
    for (const key of Object.keys(detail)) {
      const value = detail[key];
      if (value !== undefined) out[key] = value;
    }
    findings.push(out);
  };

  // ---- small helpers ------------------------------------------------------

  const styles = new Map<Element, CSSStyleDeclaration>();
  const style = (e: Element): CSSStyleDeclaration => {
    let s = styles.get(e);
    if (s === undefined) {
      s = getComputedStyle(e);
      styles.set(e, s);
    }
    return s;
  };

  /** A short, stable CSS-ish path to an element, for the report. */
  const describe = (element: Element): string => {
    const parts: string[] = [];
    for (let n: Element | null = element; n !== null && parts.length < 6; n = n.parentElement) {
      let part = n.localName;
      if (n.id !== "") {
        parts.unshift(`${part}#${n.id}`);
        break;
      }
      const classes = Array.from(n.classList).slice(0, 2);
      if (classes.length > 0) part += `.${classes.join(".")}`;
      parts.unshift(part);
    }
    return parts.join(" > ");
  };

  const scrollsX = (s: CSSStyleDeclaration): boolean => s.overflowX === "auto" || s.overflowX === "scroll";
  const clipsX = (s: CSSStyleDeclaration): boolean => s.overflowX === "hidden" || s.overflowX === "clip";

  /**
   * Not rendered for a reader?  `display:none` or the 1px "visually hidden"
   * clip idiom hide a whole subtree; `visibility:hidden` hides only itself
   * (a child may override it), so it is checked on the element alone.
   */
  const boxHiddenCache = new Map<Element, boolean>();
  const boxHidden = (e: Element | null): boolean => {
    if (e === null) return false;
    const cached = boxHiddenCache.get(e);
    if (cached !== undefined) return cached;
    const s = style(e);
    let hidden = s.display === "none";
    if (!hidden && s.position === "absolute" && (s.clip !== "auto" || s.clipPath === "inset(50%)")) {
      const r = e.getBoundingClientRect();
      hidden = r.width <= 1 || r.height <= 1;
    }
    if (!hidden) hidden = boxHidden(e.parentElement);
    boxHiddenCache.set(e, hidden);
    return hidden;
  };
  const hidden = (e: Element): boolean => boxHidden(e) || style(e).visibility === "hidden" || style(e).visibility === "collapse";

  /** Has directly-owned, non-blank text, or is replaced content (an image, a control). */
  const REPLACED = new Set(["img", "svg", "video", "canvas", "iframe", "picture", "input", "select", "textarea", "button", "object", "embed"]);
  const meaningful = (e: Element): boolean => {
    if (REPLACED.has(e.localName)) return true;
    for (let c = e.firstChild; c !== null; c = c.nextSibling) {
      if (c.nodeType === 3 && (c.textContent ?? "").trim() !== "") return true;
    }
    return false;
  };

  // ---- containment classification -----------------------------------------

  /** Elements already reported (or exempted); their descendants are not reported again. */
  const reported = new Set<Element>();
  const coveredByReported = (e: Element | null): boolean => {
    for (let a = e; a !== null; a = a.parentElement) if (reported.has(a)) return true;
    return false;
  };

  interface Box {
    left: number;
    right: number;
  }

  /**
   * Walk outward from `start` to the first ancestor that scrolls or clips
   * horizontally and decide what happened to a box.
   *   scrolls                 -> contained (the scroll region is judged on its own)
   *   clips, box inside it    -> fine (if the clipper itself sticks out it is reported itself)
   *   clips, box beyond it    -> `clipped`
   *   nothing, beyond viewport-> `uncontained`
   */
  const classify = (box: Box, start: Element | null): { kind: "clipped" | "uncontained"; by?: Element } | null => {
    for (let a = start; a !== null && a !== body && a !== html; a = a.parentElement) {
      const s = style(a);
      if (scrollsX(s)) return null;
      if (clipsX(s)) {
        if (s.textOverflow === "ellipsis") return null; // deliberate truncation, visibly marked
        const ar = a.getBoundingClientRect();
        const innerLeft = ar.left + a.clientLeft;
        const innerRight = innerLeft + a.clientWidth;
        if (box.right > innerRight + TOLERANCE || box.left < innerLeft - TOLERANCE) return { kind: "clipped", by: a };
        return null;
      }
    }
    if (box.right > viewportWidth + TOLERANCE || box.left < -TOLERANCE) return { kind: "uncontained" };
    return null;
  };

  /** An in-page skip link parked wholly off-screen left/above until focused. */
  const isParkedSkipLink = (e: Element, r: DOMRect): boolean => {
    if (e.localName !== "a") return false;
    const href = e.getAttribute("href") ?? "";
    return href.startsWith("#") && (r.right <= TOLERANCE || r.bottom <= TOLERANCE);
  };

  /** Parts of an <svg> are judged through the <svg> element itself. */
  const insideSvg = (e: Element): boolean => e instanceof SVGElement && e.ownerSVGElement !== null;

  const root = document.scrollingElement ?? html;
  const everything: Element[] = [body, ...Array.from(body.querySelectorAll("*"))];

  // ---- element boxes ------------------------------------------------------
  let uncontainedCount = 0;
  for (const e of everything) {
    if (e === body || insideSvg(e)) continue; // svg internals are judged through their <svg>
    const r = e.getBoundingClientRect();
    if (r.width === 0 && r.height === 0) continue;
    if (hidden(e) || coveredByReported(e)) continue;
    const beyondViewport = r.right > viewportWidth + TOLERANCE || r.left < -TOLERANCE;
    if (beyondViewport && isParkedSkipLink(e, r)) {
      reported.add(e);
      continue;
    }
    const verdict = classify(r, e.parentElement);
    if (verdict === null) continue;
    if (verdict.kind === "clipped" && !meaningful(e)) continue; // empty boxes cut by a clip lose nothing
    reported.add(e);
    if (verdict.kind === "uncontained") uncontainedCount += 1;
    add(verdict.kind, {
      selector: describe(e),
      left: Math.round(r.left),
      right: Math.round(r.right),
      width: Math.round(r.width),
      by: verdict.by === undefined ? undefined : describe(verdict.by),
    });
  }

  // ---- text runs: a long word can overflow a box that itself fits -----------
  const walker = document.createTreeWalker(body, NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  const smallParents = new Set<Element>();
  for (let node = walker.nextNode(); node !== null; node = walker.nextNode()) {
    const text = node.textContent ?? "";
    if (text.trim() === "") continue;
    const p = node.parentElement;
    if (p === null || insideSvg(p) || hidden(p)) continue;

    // overflow of the text run itself
    if (!coveredByReported(p)) {
      range.selectNodeContents(node);
      const tr = range.getBoundingClientRect();
      if (tr.width > 0 || tr.height > 0) {
        const verdict = classify(tr, p);
        if (verdict !== null) {
          reported.add(p);
          if (verdict.kind === "uncontained") uncontainedCount += 1;
          add(verdict.kind, {
            selector: describe(p),
            text: text.trim().slice(0, 60),
            left: Math.round(tr.left),
            right: Math.round(tr.right),
            width: Math.round(tr.width),
            by: verdict.by === undefined ? undefined : describe(verdict.by),
          });
        }
      }
    }

    // rendered size of the text (font size x ancestor scale x ancestor zoom)
    if (!smallParents.has(p)) {
      let scale = 1;
      for (let a: Element | null = p; a !== null; a = a.parentElement) {
        const s = style(a);
        if (s.transform !== "none" && s.transform !== "") {
          try {
            const m = new DOMMatrix(s.transform);
            scale *= Math.min(Math.hypot(m.a, m.b), Math.hypot(m.c, m.d));
          } catch {
            /* an unparsable transform leaves the scale unchanged */
          }
        }
        const z = parseFloat((s as unknown as { zoom?: string }).zoom ?? "1");
        if (Number.isFinite(z) && z > 0) scale *= z;
      }
      const fontSize = parseFloat(style(p).fontSize);
      const rendered = fontSize * scale;
      // Diagram titles and full-size links are reader-facing figure content.
      // Enforce the MD03/MD05 16px floor without raising PF02's global threshold.
      const minimum = p.closest("figure.diagram figcaption") === null ? opts.minFont : Math.max(opts.minFont, 16);
      if (rendered < minimum) {
        smallParents.add(p);
        add("small-text", { selector: describe(p), fontSize, scale: Math.round(scale * 100) / 100, rendered: Math.round(rendered * 10) / 10, minimum });
      }
    }
  }

  // ---- page overflow, with attribution --------------------------------------
  const scrollWidth = root.scrollWidth;
  if (scrollWidth > viewportWidth + TOLERANCE) {
    // Fallback attribution for overflow no element/text box explains (for
    // example a wide ::before/::after box): find the deepest non-scrolling
    // elements whose scrollable overflow extends past the viewport.
    let via = "boxes";
    const bodyBox = body.getBoundingClientRect();
    if (uncontainedCount === 0 && (bodyBox.right > viewportWidth + TOLERANCE || bodyBox.left < -TOLERANCE)) {
      // <body> itself is wider than the viewport (for example an inline-block
      // body sized by its widest content plus margins) though no descendant is.
      via = "body-box";
      add("uncontained", { selector: describe(body), via, left: Math.round(bodyBox.left), right: Math.round(bodyBox.right), width: Math.round(bodyBox.width) });
      uncontainedCount += 1;
    }
    if (uncontainedCount === 0) {
      const overflowing = new Set<Element>();
      for (const e of everything) {
        const s = style(e);
        if (scrollsX(s) || clipsX(s) || e.clientWidth === 0 || hidden(e)) continue;
        const r = e.getBoundingClientRect();
        if (r.left + e.scrollWidth > viewportWidth + TOLERANCE && e.scrollWidth > e.clientWidth + TOLERANCE) overflowing.add(e);
      }
      for (const e of overflowing) {
        let hasDeeper = false;
        for (const other of overflowing) {
          if (other !== e && e.contains(other)) {
            hasDeeper = true;
            break;
          }
        }
        if (hasDeeper) continue;
        via = "scrollable-overflow";
        add("uncontained", { selector: describe(e), via: "scrollable-overflow", scrollWidth: e.scrollWidth, clientWidth: e.clientWidth });
        uncontainedCount += 1;
      }
    }
    add("page-overflow", { scrollWidth, viewport: viewportWidth, attributed: uncontainedCount > 0, via });
  }

  // ---- horizontally scrolling regions must be keyboard-reachable and named ---
  const hasName = (e: Element): boolean => {
    if ((e.getAttribute("aria-label") ?? "").trim() !== "") return true;
    for (const id of (e.getAttribute("aria-labelledby") ?? "").split(/\s+/)) {
      if (id === "") continue;
      const target = document.getElementById(id);
      if (target !== null && (target.textContent ?? "").trim() !== "") return true;
    }
    return false;
  };
  for (const e of everything) {
    if (e === body) continue;
    const s = style(e);
    if (!scrollsX(s) || e.scrollWidth <= e.clientWidth + TOLERANCE || hidden(e)) continue;
    const focusable = (e as HTMLElement).tabIndex >= 0;
    const named = hasName(e);
    if (!focusable || !named) add("scroll-region-inaccessible", { selector: describe(e), focusable, named });
  }

  // ---- images ---------------------------------------------------------------
  for (const img of Array.from(document.querySelectorAll("img"))) {
    if (!img.complete || img.naturalWidth === 0 || img.naturalHeight === 0 || hidden(img)) continue;
    const s = style(img);
    if (s.objectFit === "contain" || s.objectFit === "cover" || s.objectFit === "scale-down") continue;
    const r = img.getBoundingClientRect();
    const width = r.width - (parseFloat(s.paddingLeft) + parseFloat(s.paddingRight) + parseFloat(s.borderLeftWidth) + parseFloat(s.borderRightWidth));
    const height = r.height - (parseFloat(s.paddingTop) + parseFloat(s.paddingBottom) + parseFloat(s.borderTopWidth) + parseFloat(s.borderBottomWidth));
    if (!(width > 0) || !(height > 0)) continue;
    const distortion = Math.abs(width / height / (img.naturalWidth / img.naturalHeight) - 1);
    if (distortion > 0.02) add("image-distorted", { selector: describe(img), distortion: Math.round(distortion * 1000) / 1000 });
  }

  // ---- document-level checks (width independent) ------------------------------
  if (opts.documentChecks) {
    const meta = document.querySelector('meta[name="viewport"]');
    const content = meta === null ? "" : (meta.getAttribute("content") ?? "");
    if (meta === null || !/width\s*=\s*device-width/i.test(content)) add("no-viewport-meta", { content });
    if (/user-scalable\s*=\s*(no|0)/i.test(content)) add("zoom-disabled", { content });
    const maximum = /maximum-scale\s*=\s*([\d.]+)/i.exec(content);
    if (maximum !== null && parseFloat(maximum[1] ?? "") < 2) add("zoom-disabled", { content });
    // A stylesheet whose request failed still gets a (empty, opaque) sheet
    // object in Chrome, so `sheet === null` alone misses it; reading its rules
    // throws a SecurityError exactly when the load did not succeed.
    for (const link of Array.from(document.querySelectorAll('link[rel~="stylesheet"]'))) {
      const sheet = (link as HTMLLinkElement).sheet;
      let loaded = sheet !== null;
      if (sheet !== null) {
        try {
          void sheet.cssRules.length;
        } catch {
          loaded = false;
        }
      }
      if (!loaded) add("stylesheet-missing", { href: link.getAttribute("href") ?? "" });
    }
  }

  return { findings, counts };
}
