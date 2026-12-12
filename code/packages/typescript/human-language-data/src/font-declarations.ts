/**
 * Static fontspec declarations used by the book/font gates (#20430).
 *
 * One monotone cursor owns all argument scans. A failed optional argument must
 * never restart a search over the same suffix from the next declaration head.
 * This deliberately does not evaluate TeX; unsupported declarations refuse a
 * coverage certificate instead of vanishing from the measured inventory.
 */
export interface FontDeclaration {
  family: string;
  file: string;
}

export function scanFontDeclarations(
  source: string,
  inspect?: (offset: number) => void,
): FontDeclaration[] {
  let cursor = 0;
  const result: FontDeclaration[] = [];
  const read = (): string => {
    if (cursor >= source.length) return "";
    inspect?.(cursor);
    return source[cursor]!;
  };
  const fail = (message: string): never => {
    throw new Error(`font declaration at offset ${cursor}: ${message}`);
  };
  const comment = (): void => {
    while (cursor < source.length && read() !== "\n") cursor += 1;
  };
  const space = (): void => {
    while (cursor < source.length) {
      const ch = read();
      if (/\s/.test(ch)) cursor += 1;
      else if (ch === "%") comment();
      else break;
    }
  };
  // Also consume escaped control symbols such as \% and \\. Their following
  // text must not be mistaken for a comment or an executable declaration.
  const command = (): string => {
    cursor += 1;
    const start = cursor;
    while (cursor < source.length && /[A-Za-z0-9_]/.test(read())) cursor += 1;
    if (cursor === start && cursor < source.length) cursor += 1;
    return source.slice(start, cursor);
  };
  const argumentCommand = (): void => {
    if (command() === "newfontfamily") fail("nested family declaration in an unfinished argument");
  };

  while (cursor < source.length) {
    const ch = read();
    if (ch === "%") { comment(); continue; }
    if (ch !== "\\") { cursor += 1; continue; }
    if (command() !== "newfontfamily") continue;
    space();
    if (read() !== "\\") fail("expected a bare family control sequence");
    const family = command();
    if (!/^[A-Za-z0-9_]+$/.test(family)) fail("invalid family control sequence");
    space();
    if (read() === "[") {
      cursor += 1;
      let depth = 0;
      let closed = false;
      while (cursor < source.length) {
        const option = read();
        if (option === "\\") { argumentCommand(); continue; }
        if (option === "%") { comment(); continue; }
        cursor += 1;
        if (option === "{") depth += 1;
        else if (option === "}") {
          if (depth === 0) fail("unbalanced options group");
          depth -= 1;
        } else if (option === "]" && depth === 0) { closed = true; break; }
      }
      if (!closed) fail("unterminated options");
      space();
    }
    if (read() !== "{") fail("expected a braced static font name");
    cursor += 1;
    const start = cursor;
    while (cursor < source.length && read() !== "}") {
      const character = read();
      if (character === "{" || character === "\\" || character === "%") {
        fail("font name must be static, without nested groups or commands");
      }
      cursor += 1;
    }
    if (cursor === source.length) fail("unterminated font name");
    const file = source.slice(start, cursor).trim();
    if (file.length === 0) fail("empty font name");
    result.push({ family, file });
    cursor += 1;
  }
  return result;
}
