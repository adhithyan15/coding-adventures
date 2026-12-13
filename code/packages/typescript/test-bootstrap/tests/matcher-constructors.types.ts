// Compile-only public API fixture. Node's strip-types runtime tests do not
// type-check these consumer call sites, so BUILD runs this file through tsc.
import { expect } from "@coding-adventures/test-bootstrap";

class RequiredArgumentError extends Error {
  constructor(readonly code: number, message: string) {
    super(message);
  }
}

abstract class AbstractDomainError extends Error {
  constructor(readonly domain: string) {
    super(domain);
  }
}

class ConcreteDomainError extends AbstractDomainError {}

class RequiredArgumentRecord {
  constructor(readonly id: number, readonly label: string) {}
}

abstract class AbstractRecord {
  constructor(readonly id: number) {}
}

class ConcreteRecord extends AbstractRecord {
  constructor(id: number, readonly label: string) {
    super(id);
  }
}

class ZeroArgumentMarker {}

class NotAnError {
  constructor(readonly code: number) {}
}

const throwsTypedError = (): never => {
  throw new RequiredArgumentError(409, "conflict");
};

expect(throwsTypedError).toThrow(RangeError);
expect(throwsTypedError).toThrow(RequiredArgumentError);
expect(throwsTypedError).toThrow(ConcreteDomainError);
expect(throwsTypedError).toThrow(AbstractDomainError);
expect(throwsTypedError).not.toThrow(RangeError);
expect(throwsTypedError).not.toThrow(RequiredArgumentError);

expect(new RequiredArgumentRecord(7, "record")).toBeInstanceOf(RequiredArgumentRecord);
expect(new ConcreteRecord(8, "record")).toBeInstanceOf(AbstractRecord);
expect(new ZeroArgumentMarker()).toBeInstanceOf(ZeroArgumentMarker);
expect(new RangeError("range")).toBeInstanceOf(RangeError);
expect(new RequiredArgumentRecord(7, "record")).not.toBeInstanceOf(ZeroArgumentMarker);
expect(new ConcreteRecord(8, "record")).not.toBeInstanceOf(RequiredArgumentRecord);

// @ts-expect-error toThrow accepts Error constructors, not arbitrary classes.
expect(throwsTypedError).toThrow(NotAnError);

const notAConstructor = (value: number): RequiredArgumentRecord =>
  new RequiredArgumentRecord(value, "record");

// @ts-expect-error toBeInstanceOf requires a constructor, not a factory.
expect(new RequiredArgumentRecord(7, "record")).toBeInstanceOf(notAConstructor);
