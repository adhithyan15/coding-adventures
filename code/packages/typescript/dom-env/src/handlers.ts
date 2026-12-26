/**
 * # The `on…` handler properties
 *
 * `el.onclick = fn` registers `fn` as one more listener; reading it gives the
 * function back. Only a function (or an object) can be assigned: a string is
 * treated as `null`, and the `onclick="…"` **attribute** is never read here, so
 * no text becomes code (CWE-94, CWE-95).
 */
import { handlerOf, setHandler } from "./target.js";
import type { EventTarget } from "./target.js";

export type EventHandler = ((this: any, event: any) => unknown) | null;

/** The `on…` handler properties elements and the document have. */
export const EVENT_HANDLERS: readonly string[] = Object.freeze(
  [
    "abort animationend animationiteration animationstart auxclick beforeinput blur cancel change click close",
    "contextmenu copy cut dblclick drag dragend dragenter dragleave dragover dragstart drop error focus input",
    "invalid keydown keypress keyup load mousedown mouseenter mouseleave mousemove mouseout mouseover mouseup",
    "paste pointercancel pointerdown pointerenter pointerleave pointermove pointerout pointerover pointerup",
    "reset resize scroll select selectionchange submit toggle touchcancel touchend touchmove touchstart",
    "transitionend wheel",
  ]
    .join(" ")
    .split(" ")
    .map((type) => `on${type}`),
);

export function installHandlers(prototype: EventTarget): void {
  for (const name of EVENT_HANDLERS) {
    const type = name.slice(2);
    Object.defineProperty(prototype, name, {
      get: Object.freeze(function (this: EventTarget) {
        return handlerOf(this, type);
      }),
      set: Object.freeze(function (this: EventTarget, value: unknown) {
        setHandler(this, type, value);
      }),
    });
  }
}
Object.freeze(installHandlers);
