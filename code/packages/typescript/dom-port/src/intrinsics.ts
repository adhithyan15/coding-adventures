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
export const apply = Reflect.apply;
