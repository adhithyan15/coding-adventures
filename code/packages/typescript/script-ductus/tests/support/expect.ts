// ---------------------------------------------------------------------------
// `expect` with a failure message
// ---------------------------------------------------------------------------
//
// Most assertions here run inside a loop over hundreds of letters, and
// "expected 3 to be 2" does not say which letter. These suites therefore write
// `expect(value, "glyph, stroke 2")`. test-bootstrap's `expect` takes only the
// value and would drop the message silently, so this helper keeps it: a failing
// matcher is re-thrown with the message in front. Passing assertions, and the
// matchers themselves, are test-bootstrap's own.
// ---------------------------------------------------------------------------

import {
  AssertionError,
  expect as baseExpect,
} from "@coding-adventures/test-bootstrap";

function labelled<M extends object>(matchers: M, message: string): M {
  return new Proxy(matchers, {
    get(target, property) {
      const member = Reflect.get(target, property) as unknown;
      if (property === "not") return labelled(member as object, message);
      if (typeof member !== "function") return member;
      return (...args: unknown[]) => {
        try {
          return Reflect.apply(member, target, args) as unknown;
        } catch (error) {
          if (!(error instanceof AssertionError)) throw error;
          throw new AssertionError(
            `${message}: ${error.message}`,
            error.actual,
            error.expected,
          );
        }
      };
    },
  });
}

export const expect = Object.assign(
  <T>(actual: T, message?: string) => {
    const matchers = baseExpect(actual);
    return message === undefined ? matchers : labelled(matchers, message);
  },
  { arrayContaining: baseExpect.arrayContaining },
);
