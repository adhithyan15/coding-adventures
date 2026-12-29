/** A reading from one opaque monotonic origin, in milliseconds. */
export interface MonotonicTimeSource {
  readMilliseconds(): number;
}

/** Validation faults are distinct so regression always carries its prior reading. */
export type MonotonicTimeSourceReadingError =
  | (Error & {
      readonly name: "MonotonicTimeSourceReadingError";
      readonly code: "NonFiniteReading";
      readonly value: number;
      readonly previousMilliseconds?: never;
    })
  | (Error & {
      readonly name: "MonotonicTimeSourceReadingError";
      readonly code: "ReadingRegressed";
      readonly value: number;
      readonly previousMilliseconds: number;
    });

/** Structural host capability consumed only by the composition package. */
export interface PerformanceNowCapability {
  now(): number;
}
