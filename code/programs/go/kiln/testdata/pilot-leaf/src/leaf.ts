// A few branches for the pilot's tests to measure.

/** The sign of a number: -1, 0 or 1. */
export function sign(n: number): number {
  if (n > 0) {
    return 1;
  }
  if (n < 0) {
    return -1;
  }
  return 0;
}

/** The sum of a list. */
export function total(numbers: readonly number[]): number {
  let sum = 0;
  for (const n of numbers) {
    sum += n;
  }
  return sum;
}
