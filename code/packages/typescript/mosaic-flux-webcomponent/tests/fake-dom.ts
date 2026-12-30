// fake-dom.ts — just enough of Element for the bind* helpers.
//
// The helpers receive their elements as arguments, so tests need no DOM
// implementation: an object with the members a helper touches will do.
//
//   textContent            bindText
//   get/set/removeAttribute, hasAttribute   bindAttr
//   classList              bindClass
//   style                  bindStyle
//   firstChild, nextSibling, insertBefore, removeChild   bindList
//
// As in the real DOM, insertBefore MOVES a node that is already a child, and
// both insertBefore and removeChild refuse a node that is not where claimed.

export class FakeElement {
  textContent = "";
  parent: FakeElement | null = null;
  readonly children: FakeElement[] = [];
  readonly attributes = new Map<string, string>();
  readonly #classes = new Set<string>();
  readonly #styles = new Map<string, string>();

  readonly classList = {
    add: (name: string): void => void this.#classes.add(name),
    remove: (name: string): void => void this.#classes.delete(name),
    contains: (name: string): boolean => this.#classes.has(name),
  };

  readonly style = {
    setProperty: (prop: string, value: string): void => void this.#styles.set(prop, value),
    removeProperty: (prop: string): void => void this.#styles.delete(prop),
    getPropertyValue: (prop: string): string => this.#styles.get(prop) ?? "",
  };

  setAttribute(name: string, value: string): void {
    this.attributes.set(name, value);
  }
  getAttribute(name: string): string | null {
    return this.attributes.get(name) ?? null;
  }
  hasAttribute(name: string): boolean {
    return this.attributes.has(name);
  }
  removeAttribute(name: string): void {
    this.attributes.delete(name);
  }

  get firstChild(): FakeElement | null {
    return this.children[0] ?? null;
  }
  get nextSibling(): FakeElement | null {
    if (this.parent === null) return null;
    return this.parent.children[this.parent.children.indexOf(this) + 1] ?? null;
  }

  insertBefore(node: FakeElement, before: FakeElement | null): FakeElement {
    if (before !== null && before.parent !== this) throw new Error("not a child");
    if (node === before) return node;
    node.parent?.removeChild(node);
    const at = before === null ? this.children.length : this.children.indexOf(before);
    this.children.splice(at, 0, node);
    node.parent = this;
    return node;
  }
  appendChild(node: FakeElement): FakeElement {
    return this.insertBefore(node, null);
  }
  removeChild(node: FakeElement): FakeElement {
    if (node.parent !== this) throw new Error("not a child");
    this.children.splice(this.children.indexOf(node), 1);
    node.parent = null;
    return node;
  }
}

/** A fake typed as the HTMLElement the helpers declare. */
export const fakeElement = (): HTMLElement & FakeElement =>
  new FakeElement() as unknown as HTMLElement & FakeElement;
