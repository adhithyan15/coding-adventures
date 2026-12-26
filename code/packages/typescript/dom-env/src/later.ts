/**
 * # Members that a later slice owns
 *
 * Node instances are extensible, because React stores `__reactFiber$…` on
 * them. That has a cost: assigning to a member that does not exist *yet*
 * succeeds and does nothing.
 *
 * ```text
 *   input.value = "x"     no `value` accessor  ──► a new expando, silently
 *                         reserved accessor    ──► DomNotImplementedError
 * ```
 *
 * A test would then pass against a control that never changed. So every
 * member BR05 §4 assigns to a later slice has an accessor that throws, for
 * reading and for writing, on the class where a browser has it. A name no
 * slice owns stays an ordinary expando. The slice that builds a member
 * replaces its reservation with the real accessor.
 */
import { DomNotImplementedError } from "./errors.js";

export function reserve(prototype: object, slice: number, members: readonly string[]): void {
  for (const member of members) {
    const refuse = Object.freeze((): never => {
      throw new DomNotImplementedError(member, slice);
    });
    Object.defineProperty(prototype, member, { get: refuse, set: refuse });
  }
}
Object.freeze(reserve);

/** The `on…` handler properties elements and the document have (slice 3). */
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
