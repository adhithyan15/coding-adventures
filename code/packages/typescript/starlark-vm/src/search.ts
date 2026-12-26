/**
 * Substring search in linear time.
 *
 * ==========================================================================
 * Why not ``indexOf``
 * ==========================================================================
 *
 * The obvious search tries the needle at every position of the haystack. When
 * the two are repetitive, most attempts get a long way before failing:
 *
 *     haystack  aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa...   (n characters)
 *     needle    aaaaaaaabaaaaaaaa                    (m characters)
 *
 * That is about ``n * m`` comparisons. A program chooses both strings, so with
 * a million and half a million characters one instruction runs for over a
 * minute (CWE-407).
 *
 * ==========================================================================
 * Knuth-Morris-Pratt
 * ==========================================================================
 *
 * When a comparison fails after ``j`` characters matched, we already know what
 * those ``j`` characters were: the first ``j`` of the needle. So we need not
 * go back in the haystack. A table built from the needle alone says how much
 * of the match survives: ``fail[j - 1]`` is the length of the longest proper
 * prefix of the needle that also ends its first ``j`` characters.
 *
 *     needle   a  b  a  b  c
 *     fail     0  0  1  2  0
 *
 * Failing on ``c`` with ``abab`` matched, the last ``ab`` is still a match of
 * the first ``ab``, so we carry on with ``j = 2``.
 *
 * ``j`` rises at most once per haystack character and every failure lowers it,
 * so the search makes at most ``2n`` comparisons. The table is built the same
 * way in at most ``2m``.
 *
 * Short needles go to the native ``indexOf``, which is faster and, at worst,
 * {@link SHORT_NEEDLE} times ``n``.
 *
 * @module
 */

/** Needles up to this long are left to the native search. */
export const SHORT_NEEDLE = 32;

/** Settings for tests; production code uses the defaults. */
export interface SearchOptions {
  /** The longest needle given to the native search. */
  readonly shortNeedle?: number;
  /** Told about every character comparison the linear search makes. */
  readonly counter?: { step(): void };
}

/**
 * The start of each non-overlapping occurrence of ``needle`` in ``haystack``,
 * from the left, stopping after ``most``. The needle must not be empty: each
 * caller has its own meaning for that.
 */
export function findAll(
  haystack: string,
  needle: string,
  most: number = Infinity,
  { shortNeedle = SHORT_NEEDLE, counter }: SearchOptions = {},
): number[] {
  const found: number[] = [];
  const m = needle.length;
  if (m === 0 || m > haystack.length || most <= 0) return found;

  if (m <= shortNeedle) {
    let at = haystack.indexOf(needle);
    while (at !== -1 && found.length < most) {
      found.push(at);
      at = haystack.indexOf(needle, at + m);
    }
    return found;
  }

  const same = (a: string, i: number, b: string, j: number): boolean => {
    counter?.step();
    return a.charCodeAt(i) === b.charCodeAt(j);
  };

  // Extend a match of ``j`` characters by ``text[i]``, falling back until it
  // fits or nothing is left. One comparison per turn: each turn either ends the
  // call or shortens the match.
  const fail = new Int32Array(m);
  const extend = (text: string, i: number, j: number): number => {
    for (;;) {
      if (same(text, i, needle, j)) return j + 1;
      if (j === 0) return 0;
      j = fail[j - 1]!;
    }
  };

  for (let i = 1, j = 0; i < m; i++) {
    j = extend(needle, i, j);
    fail[i] = j;
  }

  for (let i = 0, j = 0; i < haystack.length; i++) {
    j = extend(haystack, i, j);
    if (j === m) {
      found.push(i - m + 1);
      if (found.length >= most) break;
      j = 0; // occurrences do not overlap
    }
  }
  return found;
}

/** ``haystack.indexOf(needle)``, in linear time. */
export function indexOfText(
  haystack: string,
  needle: string,
  options?: SearchOptions,
): number {
  if (needle.length === 0) return 0;
  return findAll(haystack, needle, 1, options)[0] ?? -1;
}

/**
 * ``haystack.split(separator, most)``, in linear time. An empty separator
 * splits into characters, which involves no search.
 */
export function splitText(
  haystack: string,
  separator: string,
  most: number = Infinity,
  options?: SearchOptions,
): string[] {
  if (separator.length === 0) {
    return haystack.split("", most === Infinity ? undefined : most);
  }
  const parts: string[] = [];
  let start = 0;
  for (const at of findAll(haystack, separator, most, options)) {
    parts.push(haystack.slice(start, at));
    start = at + separator.length;
  }
  if (parts.length < most) parts.push(haystack.slice(start));
  return parts;
}
