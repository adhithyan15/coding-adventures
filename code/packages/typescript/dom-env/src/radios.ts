/**
 * # The index of checked radios
 *
 * Checking a radio unchecks the rest of its group. Finding the group by
 * walking the tree costs the whole tree each time, so a page with thousands of
 * radios would cost their square (CWE-407). Only **checked** radios can need
 * unchecking, so only they are kept, by tree and by name:
 *
 * ```text
 *   tree root ──► name ──► byForm:   form (or none) ──► checked radios
 *                     └──► floating: checked radios with a `form` attribute
 * ```
 *
 * Those that float are also kept by the id they name, so that a form which
 * changes its id, arrives or leaves can find the radios it may now own.
 *
 * A radio without a `form` attribute belongs to the form around it, which
 * cannot change unless the radio's own subtree moves, and then it is indexed
 * again. One **with** the attribute is owned by whatever holds that id when
 * someone asks, so it is kept apart and resolved then.
 *
 * Each environment has its own index; this module holds no state.
 */

/** The checked radios of one name in one tree. */
export interface RadioName<Radio, Form> {
  readonly byForm: ReadonlyMap<Form | null, ReadonlySet<Radio>>;
  readonly floating: ReadonlySet<Radio>;
}

interface Kept<Radio, Form> {
  byForm: Map<Form | null, Set<Radio>>;
  floating: Set<Radio>;
}

export class RadioIndex<Radio extends object, Form extends object> {
  readonly #trees = new WeakMap<Form, Map<string, Kept<Radio, Form>>>();
  /** The floating radios of each tree, by the id their attribute names. */
  readonly #pointing = new WeakMap<Form, Map<string, Set<Radio>>>();
  /** How to take each indexed radio out again. */
  readonly #placed = new WeakMap<Radio, () => void>();

  name(root: Form, name: string): RadioName<Radio, Form> | undefined {
    return this.#trees.get(root)?.get(name);
  }

  anyPointing(root: Form): boolean {
    return (this.#pointing.get(root)?.size ?? 0) > 0;
  }

  pointingAt(root: Form, id: string): Radio[] {
    return [...(this.#pointing.get(root)?.get(id) ?? [])];
  }

  /** `form` is the form around the radio. */
  add(radio: Radio, root: Form, name: string, form: Form | null): void {
    const { names, kept } = this.#kept(radio, root, name);
    const set = kept.byForm.get(form) ?? new Set<Radio>();
    kept.byForm.set(form, set.add(radio));
    this.#placed.set(radio, () => {
      set.delete(radio);
      if (set.size === 0) kept.byForm.delete(form);
      this.#prune(names, name, kept);
    });
  }

  /** A radio whose `form` attribute names `id`. */
  addFloating(radio: Radio, root: Form, name: string, id: string): void {
    const { names, kept } = this.#kept(radio, root, name);
    kept.floating.add(radio);
    const ids = this.#pointing.get(root) ?? new Map<string, Set<Radio>>();
    this.#pointing.set(root, ids);
    const set = ids.get(id) ?? new Set<Radio>();
    ids.set(id, set.add(radio));
    this.#placed.set(radio, () => {
      kept.floating.delete(radio);
      set.delete(radio);
      if (set.size === 0) ids.delete(id);
      this.#prune(names, name, kept);
    });
  }

  /** The entry for one name, with `radio` taken out of wherever it was. */
  #kept(radio: Radio, root: Form, name: string): { names: Map<string, Kept<Radio, Form>>; kept: Kept<Radio, Form> } {
    this.remove(radio);
    const names = this.#trees.get(root) ?? new Map<string, Kept<Radio, Form>>();
    this.#trees.set(root, names);
    const kept = names.get(name) ?? { byForm: new Map<Form | null, Set<Radio>>(), floating: new Set<Radio>() };
    names.set(name, kept);
    return { names, kept };
  }

  // Empty entries go, or renaming a radio for ever would grow the index.
  #prune(names: Map<string, Kept<Radio, Form>>, name: string, kept: Kept<Radio, Form>): void {
    if (kept.byForm.size === 0 && kept.floating.size === 0) names.delete(name);
  }

  remove(radio: Radio): void {
    this.#placed.get(radio)?.();
    this.#placed.delete(radio);
  }
}

Object.freeze(RadioIndex.prototype);
Object.freeze(RadioIndex);
