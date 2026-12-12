/**
 * Internal-only WeakMap/WeakSet stores for `@coding-adventures/indian-music-theory`.
 *
 * This module is intentionally omitted from `package.json` `"exports"` so callers
 * cannot access or mutate internal backing state or forge internal instance brands.
 */

export const VALID_RATIO_BRAND = new WeakSet<object>();
export const VALID_SCL_PITCH_BRAND = new WeakSet<object>();
export const VALID_SCALA_SCALE_BRAND = new WeakSet<object>();
export const VALID_CURVE_POINT_BRAND = new WeakSet<object>();
export const VALID_MPE_EVENT_BRAND = new WeakSet<object>();

export const SCALA_DEGREES_STORE = new WeakMap<object, readonly unknown[]>();
export const THAAT_SWARAS_STORE = new WeakMap<object, readonly unknown[]>();
export const THAAT_SHRUTIS_STORE = new WeakMap<object, readonly number[]>();
export const MELAKARTA_SHRUTIS_STORE = new WeakMap<object, readonly number[]>();
export const RAGA_AROHA_STORE = new WeakMap<object, readonly unknown[]>();
export const RAGA_AVAROHA_STORE = new WeakMap<object, readonly unknown[]>();
export const RAGA_PAKAD_STORE = new WeakMap<object, readonly unknown[]>();
export const TALA_DIVISIONS_STORE = new WeakMap<object, readonly unknown[]>();
