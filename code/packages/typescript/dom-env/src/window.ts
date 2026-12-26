/**
 * # What else third-party code expects on `window` (BR05 §7.5)
 *
 * All inert, and fixed: there is nothing here to configure or to spy on. A
 * component that needs a clipboard or a media query takes one as a parameter.
 *
 * | member | here |
 * |---|---|
 * | `navigator` | a user agent string; no clipboard, no anything else |
 * | `location` | a frozen `http://localhost/` record; nothing navigates |
 * | `matchMedia` | no query matches; listeners are accepted and never called |
 * | `devicePixelRatio` | 1 |
 * | `requestAnimationFrame` | the injected scheduler's `frame` |
 */
import { DomBudgetError, DomRefusedError } from "./errors.js";
import { requireArgument, withinBytes } from "./names.js";
import type { Realm } from "./realm.js";

export const NAVIGATOR = Object.freeze({ userAgent: "Mozilla/5.0 (dom-env)" });

export const LOCATION = Object.freeze({
  href: "http://localhost/",
  origin: "http://localhost",
  protocol: "http:",
  host: "localhost",
  hostname: "localhost",
  port: "",
  pathname: "/",
  search: "",
  hash: "",
});

export interface MediaQueryList {
  readonly matches: boolean;
  readonly media: string;
  /** Always `null`: what is assigned is dropped. */
  onchange: null;
  addListener(listener: unknown): void;
  removeListener(listener: unknown): void;
  addEventListener(type: string, listener: unknown): void;
  removeEventListener(type: string, listener: unknown): void;
}

/** Takes anything and keeps nothing, so there is nothing to bound. */
const ignore = Object.freeze((): void => {});

export function matchMedia(realm: Realm, query: unknown): MediaQueryList {
  const media = `${query}`;
  withinBytes(media, realm.budget, "maxValueBytes");
  return Object.freeze({
    matches: false,
    media,
    get onchange(): null {
      return null;
    },
    set onchange(_listener: null) {},
    addListener: ignore,
    removeListener: ignore,
    addEventListener: ignore,
    removeEventListener: ignore,
  });
}

/**
 * The frames one environment is waiting for, by the id the caller holds.
 *
 * The scheduler is the caller's code and may be faulty: a job it runs twice,
 * or after it was withdrawn, finds no entry and does nothing; one it runs
 * inside `request` is refused.
 */
export class AnimationFrames {
  readonly #realm: Realm;
  /** Each pending frame's way to withdraw it. */
  readonly #pending = new Map<number, () => void>();
  #last = 0;

  constructor(realm: Realm) {
    this.#realm = realm;
  }

  request(callback: (time: number) => void): number {
    const realm = this.#realm;
    realm.refuseWhileMetering();
    if (typeof callback !== "function") throw new TypeError("requestAnimationFrame: not a function");
    const { scheduler } = realm;
    if (scheduler === null) throw new DomRefusedError("an animation frame without an injected scheduler");
    const { maxAnimationFrames } = realm.budget;
    if (this.#pending.size >= maxAnimationFrames) {
      throw new DomBudgetError("maxAnimationFrames", maxAnimationFrames);
    }
    const id = ++this.#last;
    let asking = true;
    const job = Object.freeze((time: number): void => {
      if (asking) throw new DomRefusedError("a scheduler that runs a job at once");
      if (!this.#pending.delete(id)) return;
      const at = Number.isFinite(time) ? time : 0;
      realm.task(() => {
        try {
          Reflect.apply(callback, undefined, [at]);
        } catch (error) {
          realm.deliver(error);
        }
      });
    });
    try {
      const cancel = realm.guard(() => scheduler.frame(job));
      if (typeof cancel !== "function") throw new TypeError("scheduler.frame must return a function");
      this.#pending.set(id, cancel);
    } finally {
      asking = false;
    }
    return id;
  }

  /** Withdraw every pending frame. One that will not go is reported. */
  reset(): void {
    const pending = [...this.#pending.values()];
    this.#pending.clear();
    for (const withdraw of pending) {
      try {
        this.#realm.guard(withdraw);
      } catch (error) {
        this.#realm.defer(error);
      }
    }
  }

  cancel(handle: unknown): void {
    requireArgument(arguments.length, "cancelAnimationFrame");
    this.#realm.refuseWhileMetering();
    const id = Number(handle);
    const withdraw = this.#pending.get(id);
    if (withdraw === undefined) return;
    this.#pending.delete(id);
    this.#realm.guard(withdraw);
  }
}

Object.freeze(matchMedia);
Object.freeze(AnimationFrames.prototype);
Object.freeze(AnimationFrames);
