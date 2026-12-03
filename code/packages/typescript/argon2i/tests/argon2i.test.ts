import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { argon2i, argon2iHex } from "../src/index.js";

function filled(len: number, byte: number): Uint8Array {
  return new Uint8Array(len).fill(byte);
}

function hexToBytes(hex: string): Uint8Array {
  const out = new Uint8Array(hex.length / 2);
  for (let i = 0; i < out.length; i++) {
    out[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  }
  return out;
}

function bytesToHex(bytes: Uint8Array): string {
  let hex = "";
  for (const b of bytes) hex += b.toString(16).padStart(2, "0");
  return hex;
}

// --- RFC 9106 §5.2 canonical test vector ----------------------------------

const RFC_PASSWORD = filled(32, 0x01);
const RFC_SALT = filled(16, 0x02);
const RFC_KEY = filled(8, 0x03);
const RFC_AD = filled(12, 0x04);
const RFC_EXPECTED = hexToBytes(
  "c814d9d1dc7f37aa13f0d77f2494bda1c8de6b016dd388d29952a4c4672b6ce8",
);

describe("argon2i — RFC 9106 §5.2", () => {
  it("matches the canonical RFC vector", () => {
    const tag = argon2i(
      RFC_PASSWORD,
      RFC_SALT,
      3, 32, 4, 32,
      { key: RFC_KEY, associatedData: RFC_AD },
    );
    expect(bytesToHex(tag)).toBe(bytesToHex(RFC_EXPECTED));
  });

  it("hex form matches bytes form", () => {
    const tag = argon2i(RFC_PASSWORD, RFC_SALT, 3, 32, 4, 32);
    const hex = argon2iHex(RFC_PASSWORD, RFC_SALT, 3, 32, 4, 32);
    expect(hex).toBe(bytesToHex(tag));
  });
});

describe("argon2i — parameter validation", () => {
  const pw = new Uint8Array([0x70, 0x77]);
  const salt8 = new TextEncoder().encode("saltsalt");

  it("rejects short salt", () => {
    expect(() => argon2i(pw, new TextEncoder().encode("short"), 1, 8, 1, 32))
      .toThrow(/salt/);
  });

  it("rejects tag_length < 4", () => {
    expect(() => argon2i(pw, salt8, 1, 8, 1, 3)).toThrow(/tagLength/);
  });

  it("rejects memory below 8*p", () => {
    expect(() => argon2i(pw, salt8, 1, 1, 1, 32)).toThrow(/memoryCost/);
  });

  it("rejects time_cost = 0", () => {
    expect(() => argon2i(pw, salt8, 0, 8, 1, 32)).toThrow(/timeCost/);
  });

  it("rejects parallelism = 0", () => {
    expect(() => argon2i(pw, salt8, 1, 8, 0, 32)).toThrow(/parallelism/);
  });

  it("rejects unsupported version", () => {
    expect(() => argon2i(pw, salt8, 1, 8, 1, 32, { version: 0x10 }))
      .toThrow(/v1\.3/);
  });

  it("rejects non-Uint8Array password", () => {
    expect(() => argon2i("not bytes" as unknown as Uint8Array, salt8, 1, 8, 1, 32))
      .toThrow(/password/);
  });
});

describe("argon2i — deterministic sanity", () => {
  const pw = new TextEncoder().encode("password");
  const salt = new TextEncoder().encode("somesalt");

  it("is deterministic for fixed inputs", () => {
    const a = argon2i(pw, salt, 1, 8, 1, 32);
    const b = argon2i(pw, salt, 1, 8, 1, 32);
    expect(bytesToHex(a)).toBe(bytesToHex(b));
    expect(a.length).toBe(32);
  });

  it("differs on password change", () => {
    const a = argon2i(new TextEncoder().encode("password1"), salt, 1, 8, 1, 32);
    const b = argon2i(new TextEncoder().encode("password2"), salt, 1, 8, 1, 32);
    expect(bytesToHex(a)).not.toBe(bytesToHex(b));
  });

  it("differs on salt change", () => {
    const a = argon2i(pw, new TextEncoder().encode("saltsalt"), 1, 8, 1, 32);
    const b = argon2i(pw, new TextEncoder().encode("saltsal2"), 1, 8, 1, 32);
    expect(bytesToHex(a)).not.toBe(bytesToHex(b));
  });

  it("is bound to the key", () => {
    const a = argon2i(pw, new TextEncoder().encode("saltsalt"), 1, 8, 1, 32);
    const b = argon2i(pw, new TextEncoder().encode("saltsalt"), 1, 8, 1, 32,
      { key: new TextEncoder().encode("secret!!") });
    expect(bytesToHex(a)).not.toBe(bytesToHex(b));
  });

  it("is bound to the associated data", () => {
    const a = argon2i(pw, new TextEncoder().encode("saltsalt"), 1, 8, 1, 32);
    const b = argon2i(pw, new TextEncoder().encode("saltsalt"), 1, 8, 1, 32,
      { associatedData: new TextEncoder().encode("ad") });
    expect(bytesToHex(a)).not.toBe(bytesToHex(b));
  });
});

describe("argon2i — tag length", () => {
  const pw = new TextEncoder().encode("password");
  const salt = new TextEncoder().encode("saltsalt");

  for (const T of [4, 16, 32, 64, 65, 128]) {
    it(`emits exactly ${T} bytes`, () => {
      const tag = argon2i(pw, salt, 1, 8, 1, T);
      expect(tag.length).toBe(T);
    });
  }
});

describe("argon2i — edges", () => {
  it("works with p=4, m=32", () => {
    const tag = argon2i(RFC_PASSWORD, RFC_SALT, 3, 32, 4, 32);
    expect(tag.length).toBe(32);
  });

  it("distinct tags across t=1,2,3", () => {
    const pw = new TextEncoder().encode("password");
    const salt = new TextEncoder().encode("saltsalt");
    const t1 = bytesToHex(argon2i(pw, salt, 1, 8, 1, 32));
    const t2 = bytesToHex(argon2i(pw, salt, 2, 8, 1, 32));
    const t3 = bytesToHex(argon2i(pw, salt, 3, 8, 1, 32));
    expect(new Set([t1, t2, t3]).size).toBe(3);
  });
});
