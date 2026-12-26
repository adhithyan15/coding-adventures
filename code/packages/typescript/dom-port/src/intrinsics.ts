/**
 * # Built-ins taken once, when the module loads
 *
 * A function a caller hands us carries whatever properties the caller put on
 * it, including its own `bind`, `call` and `apply`. Asking it for any of them
 * runs caller code and can swap the function (CWE-20). `apply` is the
 * engine's own "call this with these", taken here before any caller runs, so
 * nothing on the function itself is read.
 *
 * ```text
 *   fn.bind(o)          reads fn.bind     the caller answers
 *   apply(fn, o, args)  reads nothing     fn runs, with `o` as `this`
 * ```
 */
const reflectApply = Reflect.apply;

/*
 * A wrapper of our own, so that freezing it (CWE-471) freezes nothing that is
 * not ours.
 */
export const apply = Object.freeze(
  (fn: Function, self: unknown, args: readonly unknown[]): unknown => reflectApply(fn, self, args),
);

/*
 * A caller's options may inherit from `Object.prototype`, which any code in
 * the program may have written to. An option is one the caller wrote on the
 * object itself; anything else is absent (CWE-1321).
 */
export const own = Object.freeze(
  <T extends object, K extends keyof T>(options: T, key: K): T[K] | undefined =>
    Object.hasOwn(options, key) ? options[key] : undefined,
);
