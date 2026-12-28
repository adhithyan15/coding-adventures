/**
 * quote -- names and messages as they may be shown on a terminal (#23067).
 *
 * A file name may hold any byte but NUL and `/`. Written out as it is, a name
 * can clear the screen (ESC), ring the bell, forge a second message (newline),
 * or reorder the letters around it (the bidirectional controls of "Trojan
 * Source", CVE-2021-42574). So:
 *
 *     a MESSAGE           always escaped
 *     a LISTING on stdout escaped where GNU escapes it, otherwise as it is
 *     file CONTENTS       never touched: `cat` writes bytes
 *
 * The forms, all GNU's:
 *
 *     printable  any text               a\x1bb
 *     quotef     NAME in "tool: NAME:"  'a'$'\033''b'     only if it needs it
 *     quoteaf    NAME inside a message  'a'$'\033''b'     always quoted
 *     shellName  `ls` on a terminal     as quotef, but ':' needs no quotes
 *     cEscape    `tar -t`               a\033b
 *     cQuote     `diff` headers         "a\033b"
 *
 * GNU, in a UTF-8 locale, leaves the bidirectional controls as they are. Here
 * they are escaped with the other controls.
 *
 * This module imports nothing, so anything may import it.
 *
 * @module quote
 */

/** C0, DEL, C1, the line and paragraph separators, the bidi controls. */
const UNSAFE = /[\x00-\x1f\x7f-\x9f\u061c\u200e\u200f\u2028\u2029\u202a-\u202e\u2066-\u2069]/;
const UNSAFE_ALL = new RegExp(UNSAFE.source, "g");

const hex = (c: string): string => {
  const code = c.charCodeAt(0);
  return code < 0x100
    ? `\\x${code.toString(16).padStart(2, "0")}`
    : `\\u{${code.toString(16)}}`;
};

/** Text with every unsafe character written as `\xNN` or `\u{NNNN}`. */
export function printable(text: string): string {
  return text.replace(UNSAFE_ALL, hex);
}

/** A whole message for stderr: as `printable`, but its lines and tabs stand. */
export function printableLines(text: string): string {
  return text.replace(UNSAFE_ALL, (c) => (c === "\n" || c === "\t" ? c : hex(c)));
}

/** Each unsafe character replaced by `?`, as GNU `df` shows a mount point. */
export function questionMarks(text: string): string {
  return text.replace(UNSAFE_ALL, "?");
}

const NAMED: Record<number, string> = {
  7: "\\a",
  8: "\\b",
  9: "\\t",
  10: "\\n",
  11: "\\v",
  12: "\\f",
  13: "\\r",
};

const octal = (byte: number): string => `\\${byte.toString(8).padStart(3, "0")}`;

/** One character, as the bytes it was in the name, each escaped for C. */
const escaped = (c: string): string =>
  NAMED[c.charCodeAt(0)] ?? [...Buffer.from(c, "utf-8")].map(octal).join("");

/**
 * gnulib's "shell-escape" style: a word a shell would read back as the name.
 * Unsafe characters go in `$'...'`, between runs of `'...'`.
 */
function shellQuote(
  characters: ReadonlyArray<{ text: string; escape: string | null }>,
  always: boolean,
  colon: boolean,
): string {
  const plain = characters.map((c) => c.text).join("");
  const unsafe = characters.some((c) => c.escape !== null);
  const needed =
    always ||
    unsafe ||
    plain === "" ||
    plain === "{" ||
    plain === "}" ||
    /^[#~]|[ !"$&'()*;<=>?[\\^`|]/.test(plain) ||
    (colon && plain.includes(":"));
  if (!needed) return plain;
  // `"a'b"` reads better than `'a'\''b'`, where nothing in it means anything.
  // `!` does: an interactive shell expands it even inside double quotes.
  if (!unsafe && plain.includes("'") && !/["$`\\!]/.test(plain)) return `"${plain}"`;

  let out = "'";
  let escaping = false;
  for (const { text, escape } of characters) {
    if (escape !== null) {
      if (!escaping) out += "'$'";
      out += escape;
    } else {
      if (escaping) out += "''";
      out += text === "'" ? "'\\''" : text;
    }
    escaping = escape !== null;
  }
  return `${out}'`;
}

const characters = (name: string) =>
  [...name].map((text) => ({ text, escape: UNSAFE.test(text) ? escaped(text) : null }));

/** A name in front of a colon, `tool: NAME: why`: quoted if it needs to be. */
export function quotef(name: string): string {
  return shellQuote(characters(name), false, true);
}

/** A name in the middle of a message: always quoted. */
export function quoteaf(name: string): string {
  return shellQuote(characters(name), true, false);
}

/** A name in a listing for a terminal (`ls`), or in an `xargs -t` command. */
export function shellName(name: string): string {
  return shellQuote(characters(name), false, false);
}

/**
 * A name on standard output. A terminal would obey whatever is in it, so there
 * it is quoted, as `ls` quotes it. A pipe or a file gets the name's own bytes,
 * which is what the next program needs.
 *
 * `terminal` is the stream's `isTTY`; `form` is how a terminal is to see it.
 */
export function onTerminal(
  name: string,
  terminal: boolean | undefined,
  form: (name: string) => string = shellName,
): string {
  return terminal === true ? form(name) : name;
}

/** `quotef` for a name that is not UTF-8: each byte outside ASCII is escaped. */
export function quotefBytes(name: Buffer): string {
  const bytes = [...name].map((byte) => {
    const text = String.fromCharCode(byte);
    return { text, escape: byte < 0x20 || byte >= 0x7f ? (NAMED[byte] ?? octal(byte)) : null };
  });
  return shellQuote(bytes, false, true);
}

/** A name as `tar -t` lists it: C escapes, and a backslash doubled. */
export function cEscape(name: string): string {
  return name.replace(/\\/g, "\\\\").replace(UNSAFE_ALL, escaped);
}

/**
 * A name as a `diff` header carries it: in C quotes if it holds a space, a
 * quote, a backslash or anything outside printable ASCII, so that the header
 * can be read back. It is a patch format and not a shell word: a `!` stays as
 * it is inside the quotes, as GNU writes it and `patch` reads it.
 */
export function cQuote(name: string): string {
  if (!/[^\x21-\x7e]|["\\]/.test(name)) return name;
  const body = name.replace(/["\\]|[^\x20-\x7e]/gu, (c) =>
    c === '"' || c === "\\" ? `\\${c}` : escaped(c),
  );
  return `"${body}"`;
}

const REASONS: Record<string, string> = {
  EACCES: "Permission denied",
  EAGAIN: "Resource temporarily unavailable",
  EBADF: "Bad file descriptor",
  EBUSY: "Device or resource busy",
  EEXIST: "File exists",
  EFBIG: "File too large",
  EINVAL: "Invalid argument",
  EIO: "Input/output error",
  EISDIR: "Is a directory",
  ELOOP: "Too many levels of symbolic links",
  EMFILE: "Too many open files",
  ENAMETOOLONG: "File name too long",
  ENOENT: "No such file or directory",
  ENOSPC: "No space left on device",
  ENOTDIR: "Not a directory",
  ENOTEMPTY: "Directory not empty",
  ENXIO: "No such device or address",
  EPERM: "Operation not permitted",
  EPIPE: "Broken pipe",
  EROFS: "Read-only file system",
  EXDEV: "Invalid cross-device link",
};

/**
 * What went wrong, in GNU's words. Node's own message for a system error
 * repeats the path, unescaped, so it is cut back to the description.
 */
export function reason(err: unknown): string {
  const { code, message } = (err ?? {}) as NodeJS.ErrnoException;
  if (message === undefined) return printable(String(err));
  // No code: not a system error, so the words are all there is.
  if (code === undefined) return printable(message);
  return (
    REASONS[code] ??
    printable(message.replace(/^[A-Z][A-Z0-9]+: /, "").replace(/, [a-z]+( '[\s\S]*)?$/, ""))
  );
}

/**
 * The message for something caught far from where it was thrown: a system
 * error says which path and why; anything else was worded by whoever threw it.
 */
export function failure(err: unknown): string {
  const { syscall, path, message } = (err ?? {}) as NodeJS.ErrnoException;
  if (message === undefined) return printable(String(err));
  if (syscall === undefined) return printableLines(message);
  return path === undefined ? reason(err) : `${quotef(path)}: ${reason(err)}`;
}
