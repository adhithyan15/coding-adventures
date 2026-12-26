/**
 * # Event objects
 *
 * ```text
 *   Event
 *   ├── CustomEvent      detail
 *   ├── SubmitEvent      submitter
 *   └── UIEvent          view, detail
 *       ├── MouseEvent     coordinates, buttons, modifiers, relatedTarget
 *       ├── KeyboardEvent  key, code, modifiers
 *       ├── FocusEvent     relatedTarget
 *       └── InputEvent     data, inputType
 * ```
 *
 * An init dictionary is read **own properties only, each once** (CWE-1321):
 * a polluted `Object.prototype.bubbles` changes nothing. An object handed in,
 * such as `detail`, is stored as it is and never copied or merged.
 *
 * What dispatch works with lives in a private {@link EventState}, not in the
 * public getters: instances stay extensible (Testing Library defines `keyCode`
 * on them), and a shadowed getter must not steer the dispatch (CWE-693). The
 * private field is also the brand: `Object.create(Event.prototype)` and Node's
 * own `Event` are not events here (CWE-843).
 *
 * `isTrusted` is always false. There is no clock: `timeStamp` is the number of
 * the event's first dispatch in its environment, and 0 before that.
 */
/** `preventDefault`, which a passive listener and a fixed event both ignore. */
export function cancel(state: EventState): void {
  if (state.cancelable && !state.passive) state.canceled = true;
}

import type { Realm } from "./realm.js";

export interface EventState {
  readonly type: string;
  readonly bubbles: boolean;
  readonly cancelable: boolean;
  readonly composed: boolean;
  /** Set by `MouseEvent`: only its `click` has a default action. */
  mouse: boolean;
  /** `relatedTarget` and `submitter`, checked for their environment. */
  readonly others: unknown[];
  target: object | null;
  currentTarget: object | null;
  phase: 0 | 1 | 2 | 3;
  stop: boolean;
  immediate: boolean;
  canceled: boolean;
  passive: boolean;
  dispatching: boolean;
  /** Set for each dispatch: its room in the task was taken beforehand. */
  reserved: boolean;
  path: readonly object[];
  /** Fixed by the first dispatch. */
  realm: Realm | null;
  timeStamp: number;
}

// ── Reading an init dictionary ─────────────────────────────────────────────

function own(init: object | undefined, key: string): unknown {
  return init !== undefined && Object.hasOwn(init, key) ? (init as Record<string, unknown>)[key] : undefined;
}

function dictionary(init: unknown): object | undefined {
  if (init === undefined || init === null) return undefined;
  if (typeof init !== "object") throw new TypeError("an event init must be an object");
  return init;
}

const flag = (init: object | undefined, key: string): boolean => Boolean(own(init, key));

function num(init: object | undefined, key: string): number {
  const value = own(init, key);
  const result = value === undefined ? 0 : Number(value);
  if (!Number.isFinite(result)) throw new TypeError("an event number must be finite");
  return result;
}

function text(init: object | undefined, key: string): string {
  const value = own(init, key);
  return value === undefined ? "" : `${value}`;
}

function reference(init: object | undefined, key: string): object | null {
  const value = own(init, key);
  if (value === undefined || value === null) return null;
  if (typeof value !== "object" && typeof value !== "function") {
    throw new TypeError("an event target or view must be an object");
  }
  return value;
}

/** The state of a real event, or `null` for anything else. */
export let stateOf: (value: unknown) => EventState | null;

export interface EventInit {
  readonly bubbles?: boolean;
  readonly cancelable?: boolean;
  readonly composed?: boolean;
}

export class Event {
  static readonly NONE = 0;
  static readonly CAPTURING_PHASE = 1;
  static readonly AT_TARGET = 2;
  static readonly BUBBLING_PHASE = 3;
  readonly #state: EventState;

  static {
    stateOf = (value) => (typeof value === "object" && value !== null && #state in value ? value.#state : null);
  }

  constructor(type: string, init?: EventInit) {
    if (arguments.length === 0) throw new TypeError("an event needs a type");
    const read = dictionary(init);
    this.#state = {
      type: `${type}`,
      bubbles: flag(read, "bubbles"),
      cancelable: flag(read, "cancelable"),
      composed: flag(read, "composed"),
      mouse: false,
      others: [],
      target: null,
      currentTarget: null,
      phase: 0,
      stop: false,
      immediate: false,
      canceled: false,
      passive: false,
      dispatching: false,
      reserved: false,
      path: [],
      realm: null,
      timeStamp: 0,
    };
  }

  get type(): string {
    return this.#state.type;
  }
  get bubbles(): boolean {
    return this.#state.bubbles;
  }
  get cancelable(): boolean {
    return this.#state.cancelable;
  }
  get composed(): boolean {
    return this.#state.composed;
  }
  get target(): any {
    return this.#state.target;
  }
  get currentTarget(): any {
    return this.#state.currentTarget;
  }
  get eventPhase(): number {
    return this.#state.phase;
  }
  get defaultPrevented(): boolean {
    return this.#state.canceled;
  }
  get isTrusted(): boolean {
    return false;
  }
  get timeStamp(): number {
    return this.#state.timeStamp;
  }

  preventDefault(): void {
    cancel(this.#state);
  }

  /** The legacy spelling, which React reads. */
  get returnValue(): boolean {
    return !this.#state.canceled;
  }
  set returnValue(value: boolean) {
    if (!value) cancel(this.#state);
  }

  stopPropagation(): void {
    this.#state.stop = true;
  }

  stopImmediatePropagation(): void {
    this.#state.stop = true;
    this.#state.immediate = true;
  }

  get cancelBubble(): boolean {
    return this.#state.stop;
  }
  set cancelBubble(value: boolean) {
    if (value) this.#state.stop = true;
  }

  /** A copy of the path while in flight, target first; empty otherwise. */
  composedPath(): object[] {
    return [...this.#state.path];
  }
}

export interface CustomEventInit extends EventInit {
  readonly detail?: unknown;
}

export class CustomEvent extends Event {
  readonly #detail: unknown;

  constructor(type: string, init?: CustomEventInit) {
    // `arguments`, so that a missing type stays missing for the base class.
    super(...(arguments as unknown as [string, CustomEventInit?]));
    const detail = own(dictionary(init), "detail");
    this.#detail = detail === undefined ? null : detail;
  }

  get detail(): unknown {
    return this.#detail;
  }
}

export interface SubmitEventInit extends EventInit {
  readonly submitter?: object | null;
}

export class SubmitEvent extends Event {
  readonly #submitter: object | null;

  constructor(type: string, init?: SubmitEventInit) {
    super(...(arguments as unknown as [string, SubmitEventInit?]));
    this.#submitter = reference(dictionary(init), "submitter");
    stateOf(this)!.others.push(this.#submitter);
  }

  get submitter(): any {
    return this.#submitter;
  }
}

export interface UIEventInit extends EventInit {
  readonly view?: object | null;
  readonly detail?: number;
}

export class UIEvent extends Event {
  readonly #view: object | null;
  readonly #detail: number;

  constructor(type: string, init?: UIEventInit) {
    super(...(arguments as unknown as [string, UIEventInit?]));
    const read = dictionary(init);
    this.#view = reference(read, "view");
    this.#detail = num(read, "detail");
  }

  get view(): any {
    return this.#view;
  }
  get detail(): number {
    return this.#detail;
  }
}

export interface ModifierInit extends UIEventInit {
  readonly ctrlKey?: boolean;
  readonly shiftKey?: boolean;
  readonly altKey?: boolean;
  readonly metaKey?: boolean;
}

/** The four modifier keys, which mouse and keyboard events both report. */
function modifiers(init: object | undefined): Readonly<Record<"Control" | "Shift" | "Alt" | "Meta", boolean>> {
  return Object.freeze({
    Control: flag(init, "ctrlKey"),
    Shift: flag(init, "shiftKey"),
    Alt: flag(init, "altKey"),
    Meta: flag(init, "metaKey"),
  });
}

const holds = (keys: ReturnType<typeof modifiers>, name: string): boolean =>
  Object.hasOwn(keys, `${name}`) && keys[`${name}` as keyof typeof keys];

export interface MouseEventInit extends ModifierInit {
  readonly screenX?: number;
  readonly screenY?: number;
  readonly clientX?: number;
  readonly clientY?: number;
  readonly movementX?: number;
  readonly movementY?: number;
  readonly button?: number;
  readonly buttons?: number;
  readonly relatedTarget?: object | null;
}

export class MouseEvent extends UIEvent {
  readonly #keys: ReturnType<typeof modifiers>;
  readonly #numbers: Readonly<Record<string, number>>;
  readonly #related: object | null;

  constructor(type: string, init?: MouseEventInit) {
    super(...(arguments as unknown as [string, MouseEventInit?]));
    const read = dictionary(init);
    this.#keys = modifiers(read);
    this.#numbers = Object.freeze({
      screenX: num(read, "screenX"),
      screenY: num(read, "screenY"),
      clientX: num(read, "clientX"),
      clientY: num(read, "clientY"),
      movementX: num(read, "movementX"),
      movementY: num(read, "movementY"),
      button: num(read, "button"),
      buttons: num(read, "buttons"),
    });
    this.#related = reference(read, "relatedTarget");
    const state = stateOf(this)!;
    state.mouse = true;
    state.others.push(this.#related);
  }

  get screenX(): number {
    return this.#numbers.screenX;
  }
  get screenY(): number {
    return this.#numbers.screenY;
  }
  get clientX(): number {
    return this.#numbers.clientX;
  }
  get clientY(): number {
    return this.#numbers.clientY;
  }
  /** Nothing scrolls, so page coordinates are client coordinates. */
  get pageX(): number {
    return this.#numbers.clientX;
  }
  get pageY(): number {
    return this.#numbers.clientY;
  }
  get movementX(): number {
    return this.#numbers.movementX;
  }
  get movementY(): number {
    return this.#numbers.movementY;
  }
  get button(): number {
    return this.#numbers.button;
  }
  get buttons(): number {
    return this.#numbers.buttons;
  }
  get ctrlKey(): boolean {
    return this.#keys.Control;
  }
  get shiftKey(): boolean {
    return this.#keys.Shift;
  }
  get altKey(): boolean {
    return this.#keys.Alt;
  }
  get metaKey(): boolean {
    return this.#keys.Meta;
  }
  get relatedTarget(): any {
    return this.#related;
  }
  getModifierState(name: string): boolean {
    return holds(this.#keys, name);
  }
}

export interface KeyboardEventInit extends ModifierInit {
  readonly key?: string;
  readonly code?: string;
  readonly location?: number;
  readonly repeat?: boolean;
  readonly isComposing?: boolean;
  readonly charCode?: number;
  readonly keyCode?: number;
  readonly which?: number;
}

export class KeyboardEvent extends UIEvent {
  readonly #keys: ReturnType<typeof modifiers>;
  readonly #key: string;
  readonly #code: string;
  readonly #repeat: boolean;
  readonly #composing: boolean;
  readonly #numbers: Readonly<Record<string, number>>;

  constructor(type: string, init?: KeyboardEventInit) {
    super(...(arguments as unknown as [string, KeyboardEventInit?]));
    const read = dictionary(init);
    this.#keys = modifiers(read);
    this.#key = text(read, "key");
    this.#code = text(read, "code");
    this.#repeat = flag(read, "repeat");
    this.#composing = flag(read, "isComposing");
    this.#numbers = Object.freeze({
      location: num(read, "location"),
      charCode: num(read, "charCode"),
      keyCode: num(read, "keyCode"),
      which: num(read, "which"),
    });
  }

  get key(): string {
    return this.#key;
  }
  get code(): string {
    return this.#code;
  }
  get repeat(): boolean {
    return this.#repeat;
  }
  get isComposing(): boolean {
    return this.#composing;
  }
  get location(): number {
    return this.#numbers.location;
  }
  get charCode(): number {
    return this.#numbers.charCode;
  }
  get keyCode(): number {
    return this.#numbers.keyCode;
  }
  get which(): number {
    return this.#numbers.which;
  }
  get ctrlKey(): boolean {
    return this.#keys.Control;
  }
  get shiftKey(): boolean {
    return this.#keys.Shift;
  }
  get altKey(): boolean {
    return this.#keys.Alt;
  }
  get metaKey(): boolean {
    return this.#keys.Meta;
  }
  getModifierState(name: string): boolean {
    return holds(this.#keys, name);
  }
}

export interface FocusEventInit extends UIEventInit {
  readonly relatedTarget?: object | null;
}

export class FocusEvent extends UIEvent {
  readonly #related: object | null;

  constructor(type: string, init?: FocusEventInit) {
    super(...(arguments as unknown as [string, FocusEventInit?]));
    this.#related = reference(dictionary(init), "relatedTarget");
    stateOf(this)!.others.push(this.#related);
  }

  get relatedTarget(): any {
    return this.#related;
  }
}

export interface InputEventInit extends UIEventInit {
  readonly data?: string | null;
  readonly inputType?: string;
  readonly isComposing?: boolean;
}

export class InputEvent extends UIEvent {
  readonly #data: string | null;
  readonly #inputType: string;
  readonly #composing: boolean;

  constructor(type: string, init?: InputEventInit) {
    super(...(arguments as unknown as [string, InputEventInit?]));
    const read = dictionary(init);
    const data = own(read, "data");
    this.#data = data === null || data === undefined ? null : `${data}`;
    this.#inputType = text(read, "inputType");
    this.#composing = flag(read, "isComposing");
  }

  get data(): string | null {
    return this.#data;
  }
  get inputType(): string {
    return this.#inputType;
  }
  get isComposing(): boolean {
    return this.#composing;
  }
}

/** Every event class, under the name it has on a browser's `window`. */
export const EVENT_CLASSES = Object.freeze({
  Event,
  CustomEvent,
  FocusEvent,
  InputEvent,
  KeyboardEvent,
  MouseEvent,
  SubmitEvent,
  UIEvent,
});

// The phase constants are also read from instances.
for (const name of ["NONE", "CAPTURING_PHASE", "AT_TARGET", "BUBBLING_PHASE"] as const) {
  Object.defineProperty(Event.prototype, name, { value: Event[name], enumerable: true });
}
for (const helper of [cancel, own, dictionary, flag, num, text, reference, modifiers, holds]) Object.freeze(helper);
for (const exported of Object.values(EVENT_CLASSES)) {
  Object.freeze(exported.prototype);
  Object.freeze(exported);
}
