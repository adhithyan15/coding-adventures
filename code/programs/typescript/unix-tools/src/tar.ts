/**
 * tar -- an archiving utility.
 *
 * === What This Program Does ===
 *
 * This is a reimplementation of the POSIX `tar` utility in TypeScript.
 * It creates, extracts, and lists archive files in the standard tar format.
 *
 * === How the tar Format Works ===
 *
 * A tar archive is a sequence of 512-byte blocks. Each file in the
 * archive is represented by:
 *
 * 1. A **header block** (512 bytes) containing metadata:
 *    - File name (100 bytes, null-terminated)
 *    - File mode (8 bytes, octal ASCII)
 *    - Owner UID (8 bytes, octal ASCII)
 *    - Owner GID (8 bytes, octal ASCII)
 *    - File size (12 bytes, octal ASCII)
 *    - Modification time (12 bytes, octal ASCII, Unix timestamp)
 *    - Checksum (8 bytes, octal ASCII)
 *    - Type flag (1 byte: '0'=file, '2'=symbolic link, '5'=directory)
 *    - Link name (100 bytes)
 *    - ... plus other fields up to 512 bytes total
 *
 * 2. **Data blocks** containing the file contents, padded to a
 *    multiple of 512 bytes.
 *
 * The archive ends with two consecutive 512-byte blocks of zeros
 * (the "end-of-archive" marker).
 *
 * === Example: A Small Archive ===
 *
 *     Block 0:   Header for "hello.txt" (size=13, mode=0o644)
 *     Block 1:   "Hello, world!\n" + 499 bytes of padding
 *     Block 2:   Header for "subdir/" (type=directory)
 *     Block 3-4: Two zero blocks (end-of-archive)
 *
 * === Header Layout ===
 *
 *     Offset  Size  Field
 *     ------  ----  -----
 *     0       100   File name
 *     100     8     File mode (octal)
 *     108     8     Owner UID (octal)
 *     116     8     Group GID (octal)
 *     124     12    File size (octal)
 *     136     12    Modification time (octal, Unix epoch)
 *     148     8     Header checksum
 *     156     1     Type flag ('0'=file, '2'=link, '5'=directory)
 *     157     100   Link name
 *     257     6     Magic ("ustar")
 *     263     2     Version ("00")
 *     265     32    Owner name
 *     297     32    Group name
 *     329     8     Device major
 *     337     8     Device minor
 *     345     155   Filename prefix (for names > 100 chars)
 *     500     12    Padding (zeros)
 *
 * @module tar
 */

import * as fs from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import {
  Parser,
  flagValues,
  isLossy,
  lossyNameMessage,
  operands,
  workingDirectory,
} from "./unix-parser.js";
import { faithfulName, joinPath, resolveAllowingMissing } from "./physical-path.js";
import { runAsTool } from "./node-io.js";
import type { ToolHost } from "./tool-io.js";
import {
  assertNoSymlink,
  assertAllowedType,
  assertFitsHeader,
  assertSafeName,
  resolveInside,
  type PathInspector,
} from "./tar-safety.js";
import { cEscape, failure, quoteaf } from "./quote.js";
import { readInput } from "./input.js";

// ---------------------------------------------------------------------------
// Locate the JSON spec file.
// ---------------------------------------------------------------------------

const __filename_tar = fileURLToPath(import.meta.url);
const __dirname_tar = path.dirname(__filename_tar);
const SPEC_FILE = path.resolve(__dirname_tar, "..", "tar.json");

// ---------------------------------------------------------------------------
// Constants: Tar format details.
// ---------------------------------------------------------------------------

/** Every block in a tar archive is exactly 512 bytes. */
const BLOCK_SIZE = 512;

/** The magic string for POSIX/ustar format. */
const USTAR_MAGIC = "ustar";

/** Type flag for regular files. */
const TYPE_FILE = "0";

/** Type flag for symbolic links. */
const TYPE_SYMLINK = "2";

/** Type flag for directories. */
const TYPE_DIRECTORY = "5";

// ---------------------------------------------------------------------------
// Types: Options that control tar's behavior.
// ---------------------------------------------------------------------------

/**
 * Configuration options for tar operations.
 *
 *     Flag   Option      Meaning
 *     ----   ------      -------
 *     -c     create      Create a new archive
 *     -x     extract     Extract files from an archive
 *     -t     list        List archive contents
 *     -f     file        Archive file name
 *     -v     verbose     List files processed
 *     -C     directory   Change to directory first
 */
export interface TarOptions {
  /** Operation mode. */
  operation: "create" | "extract" | "list";
  /** Archive file path (null for stdin/stdout). */
  archiveFile: string | null;
  /** Verbose output. */
  verbose: boolean;
  /** Change to this directory before operating. */
  directory: string | null;
  /** Files to include/extract. */
  files: string[];
  /** Preserve permissions on extraction. */
  preservePermissions: boolean;
  /** Don't overwrite existing files on extraction. */
  keepOldFiles: boolean;
  /** Strip this many leading path components on extraction. */
  stripComponents: number;
}

// ---------------------------------------------------------------------------
// Types: Tar header structure.
// ---------------------------------------------------------------------------

/**
 * Parsed tar header for a single entry.
 */
export interface TarHeader {
  /** File name (possibly with path). */
  name: string;
  /** File mode (permission bits). */
  mode: number;
  /** Owner UID. */
  uid: number;
  /** Group GID. */
  gid: number;
  /** File size in bytes. */
  size: number;
  /** Modification time (Unix timestamp); negative before 1970. */
  mtime: number;
  /** Type: '0' for file, '5' for directory. */
  typeflag: string;
  /** Link target name (for symbolic links). */
  linkname: string;
  /**
   * Why `name` cannot be taken for the entry's name. Such an entry is neither
   * listed nor extracted (#24043).
   */
  problem?: string;
}

// ---------------------------------------------------------------------------
// Business Logic: Write octal values into a buffer.
// ---------------------------------------------------------------------------

/**
 * Write an octal ASCII value into a buffer at the specified offset.
 *
 * Tar headers store numeric values as ASCII octal strings, padded
 * with leading zeros and terminated with a space or null.
 *
 *     writeOctal(buf, 100, 8, 0o755, "mode")
 *     => writes "0000755\0" at offset 100
 *
 * A value that does not fit is an error. Cutting its digits would record a
 * different number, and a wrong size would move every header after it. So a
 * time before 1970, or an ID past 2097151, cannot be archived by this tool.
 *
 * @param buf     The buffer to write into.
 * @param offset  Starting position in the buffer.
 * @param length  Total field length in bytes.
 * @param value   The numeric value to write.
 * @param what    The field and entry, for the message.
 */
function writeOctal(
  buf: Buffer,
  offset: number,
  length: number,
  value: number,
  what: string,
): void {
  if (!Number.isInteger(value) || value < 0 || value >= 8 ** (length - 1)) {
    throw new Error(`refusing a value that does not fit a header: ${what} ${value}`);
  }
  const str = value.toString(8).padStart(length - 1, "0");
  buf.write(str, offset, length - 1, "ascii");
  buf[offset + length - 1] = 0; // null terminator
}

// ---------------------------------------------------------------------------
// Business Logic: Read numbers, and check that a header is whole.
// ---------------------------------------------------------------------------
//
// A numeric field is normally octal text. A value too large or too low for
// that, GNU tar writes in binary, "base-256", and marks by setting the top bit
// of the first byte:
//
//     80 00 00 00 00 2d c6 c0     uid 3000000
//     ^marker       big-endian, two's complement: ff ... fc 18 is -1000
//
// A number read wrongly is worse than none: a wrong size moves every header
// after it, so that members appear or vanish (#24047). So a field is read
// exactly or the archive is refused.

/** An octal field: blanks, digits, then nothing but blanks and NULs. */
const OCTAL = /^ *[0-7]*[ \0]*$/;

/**
 * Read one numeric field.
 *
 * @param what  The field's name, for the message.
 * @param least  The lowest value allowed: 0 for all but a time.
 * @returns      A value from `least` to `Number.MAX_SAFE_INTEGER`.
 * @throws       If the field is not such a number.
 */
function readNumber(
  buf: Buffer,
  offset: number,
  length: number,
  what: string,
  least: number = 0,
): number {
  const field = buf.subarray(offset, offset + length);
  if ((field[0] & 0x80) === 0) {
    const text = field.toString("latin1");
    if (!OCTAL.test(text)) throw new Error(`not a number: its ${what} field`);
    // At most 12 octal digits, far inside the safe integers.
    return parseInt(text.replace(/\0/g, "").trim() || "0", 8);
  }
  // Drop the marker bit; the bit below it is then the sign.
  let value = BigInt(field[0] & 0x7f);
  for (const byte of field.subarray(1)) value = (value << 8n) | BigInt(byte);
  value = BigInt.asIntN(8 * length - 1, value);
  if (value < BigInt(least)) {
    throw new Error(least === 0 ? `a negative ${what}` : `too low a ${what}`);
  }
  if (value > BigInt(Number.MAX_SAFE_INTEGER)) throw new Error(`too large a ${what}`);
  return Number(value);
}

/**
 * Does the header add up to its checksum? That is the sum of its bytes with
 * the checksum field itself taken as spaces. Some old programs summed the
 * bytes as signed, and GNU tar still accepts that, so both are accepted.
 */
function checksumHolds(buf: Buffer): boolean {
  const text = buf.toString("latin1", 148, 156);
  if (!OCTAL.test(text) || !/[0-7]/.test(text)) return false;
  const stored = parseInt(text.replace(/\0/g, "").trim(), 8);
  let unsigned = 0;
  let signed = 0;
  for (let i = 0; i < BLOCK_SIZE; i++) {
    const byte = i >= 148 && i < 156 ? 0x20 : buf[i];
    unsigned += byte;
    signed += byte > 127 ? byte - 256 : byte;
  }
  return stored === unsigned || stored === signed;
}

/**
 * Read a null-terminated string from a buffer, decoded as UTF-8.
 *
 * Never as "ascii": Node does that by dropping the high bit, so byte E9 would
 * read as "i" and an entry would be written under another name (#24028).
 * Bytes that are not UTF-8 come out as U+FFFD, which the caller refuses.
 *
 * @param buf     The buffer to read from.
 * @param offset  Starting position.
 * @param length  Maximum field length.
 * @returns       The parsed string.
 */
function readString(buf: Buffer, offset: number, length: number): string {
  const raw = buf.subarray(offset, offset + length);
  const nullIdx = raw.indexOf(0);
  return raw.subarray(0, nullIdx === -1 ? raw.length : nullIdx).toString("utf-8");
}

// ---------------------------------------------------------------------------
// Business Logic: Create a tar header block.
// ---------------------------------------------------------------------------

/**
 * Create a 512-byte tar header block for a file or directory.
 *
 * The header follows the POSIX/ustar format. The checksum is
 * calculated by treating the checksum field itself as spaces,
 * summing all bytes, and storing the result as an octal value.
 *
 * @param header  The header metadata to encode.
 * @returns       A 512-byte Buffer containing the header.
 *
 * @example
 * ```ts
 * const hdr = createHeaderBlock({
 *   name: "hello.txt",
 *   mode: 0o644,
 *   uid: 1000,
 *   gid: 1000,
 *   size: 13,
 *   mtime: Math.floor(Date.now() / 1000),
 *   typeflag: "0",
 *   linkname: "",
 * });
 * // hdr is a 512-byte buffer
 * ```
 */
export function createHeaderBlock(header: TarHeader): Buffer {
  const buf = Buffer.alloc(BLOCK_SIZE, 0);

  const named = (field: string): string => `the ${field} of ${quoteaf(header.name)}:`;

  // --- Write the header fields -----------------------------------------

  // Name (0-99, 100 bytes).
  buf.write(header.name, 0, Math.min(header.name.length, 100), "ascii");

  // Mode (100-107, 8 bytes).
  writeOctal(buf, 100, 8, header.mode, named("mode"));

  // UID (108-115, 8 bytes).
  writeOctal(buf, 108, 8, header.uid, named("uid"));

  // GID (116-123, 8 bytes).
  writeOctal(buf, 116, 8, header.gid, named("gid"));

  // Size (124-135, 12 bytes).
  writeOctal(buf, 124, 12, header.size, named("size"));

  // Mtime (136-147, 12 bytes).
  writeOctal(buf, 136, 12, header.mtime, named("mtime"));

  // Leave checksum as spaces for now (148-155, 8 bytes).
  buf.fill(0x20, 148, 156); // spaces

  // Typeflag (156, 1 byte).
  buf.write(header.typeflag || "0", 156, 1, "ascii");

  // Linkname (157-256, 100 bytes).
  if (header.linkname) {
    buf.write(header.linkname, 157, Math.min(header.linkname.length, 100), "ascii");
  }

  // Magic (257-262, 6 bytes): "ustar\0".
  buf.write(USTAR_MAGIC, 257, 5, "ascii");
  buf[262] = 0;

  // Version (263-264, 2 bytes): "00".
  buf.write("00", 263, 2, "ascii");

  // --- Calculate and write the checksum --------------------------------
  // The checksum is the sum of all bytes in the header, with the
  // checksum field itself treated as all spaces (0x20).

  let checksum = 0;
  for (let i = 0; i < BLOCK_SIZE; i++) {
    checksum += buf[i];
  }

  // Write the checksum as 6 octal digits + null + space.
  const checksumStr = checksum.toString(8).padStart(6, "0");
  buf.write(checksumStr, 148, 6, "ascii");
  buf[154] = 0;
  buf[155] = 0x20;

  return buf;
}

// ---------------------------------------------------------------------------
// Business Logic: Parse a tar header block.
// ---------------------------------------------------------------------------

/**
 * Parse a 512-byte tar header block into a TarHeader structure.
 *
 * Returns null if the block is all zeros (end-of-archive marker). Otherwise
 * the checksum is verified before any field is used.
 *
 * === Long names ===
 *
 * The name field is 100 bytes. POSIX ustar splits a longer path at a "/" into
 * two fields:
 *
 *     prefix (offset 345, 155 bytes)   "very/long/directory"
 *     name   (offset 0,   100 bytes)   "file.txt"
 *     the path                         "very/long/directory/file.txt"
 *
 * Reading `name` alone gives a different, shorter path. The bytes at 345 mean
 * that only under the magic "ustar\0": GNU's "ustar  \0" keeps times there,
 * so anything there under another magic marks the header as not understood.
 *
 * @param buf  A 512-byte buffer containing the header.
 * @returns    The parsed header, or null for end-of-archive.
 * @throws     If the checksum is wrong or a numeric field cannot be read.
 */
export function parseHeaderBlock(buf: Buffer): TarHeader | null {
  // Check for end-of-archive (all zeros).
  let allZeros = true;
  for (let i = 0; i < BLOCK_SIZE; i++) {
    if (buf[i] !== 0) {
      allZeros = false;
      break;
    }
  }
  if (allZeros) return null;
  if (!checksumHolds(buf)) throw new Error("the checksum does not match");

  // Device numbers are not used, but a ustar header with junk for one is not
  // a header to trust either.
  if (buf.toString("latin1", 257, 262) === USTAR_MAGIC) {
    readNumber(buf, 329, 8, "devmajor");
    readNumber(buf, 337, 8, "devminor");
  }

  // Each field is decoded by itself: a character cut in two by a dishonest
  // split comes out as U+FFFD, and is refused.
  let name = readString(buf, 0, 100);
  let problem: string | undefined;
  const prefix = readString(buf, 345, 155);
  if (prefix !== "") {
    const posix = buf.toString("latin1", 257, 263) === `${USTAR_MAGIC}\0`;
    if (!posix) problem = `refusing a name prefix in a header that is not ustar: ${quoteaf(name)}`;
    else if (name === "") problem = `refusing a name prefix and no name: ${quoteaf(prefix)}`;
    else name = `${prefix}/${name}`;
  }

  return {
    name,
    ...(problem === undefined ? {} : { problem }),
    mode: readNumber(buf, 100, 8, "mode"),
    uid: readNumber(buf, 108, 8, "uid"),
    gid: readNumber(buf, 116, 8, "gid"),
    size: readNumber(buf, 124, 12, "size"),
    // Only a time may be negative: a file from before 1970.
    mtime: readNumber(buf, 136, 12, "mtime", -Number.MAX_SAFE_INTEGER),
    typeflag: readString(buf, 156, 1) || "0",
    linkname: readString(buf, 157, 100),
  };
}

/**
 * Read a file that `lstat` said was a regular file. `O_NOFOLLOW` covers the
 * moment in between, when it could have been swapped for a link.
 */
function readWithoutFollowing(filePath: string): Buffer {
  const { O_RDONLY, O_NOFOLLOW } = fs.constants;
  const fd = fs.openSync(filePath, O_RDONLY | (O_NOFOLLOW ?? 0));
  try {
    return fs.readFileSync(fd);
  } finally {
    fs.closeSync(fd);
  }
}

// ---------------------------------------------------------------------------
// Business Logic: Create a tar archive.
// ---------------------------------------------------------------------------

/**
 * Create a tar archive from a list of file paths.
 *
 * This function walks the list of files and directories, creating
 * header blocks and data blocks for each one. Directories are
 * recursively included.
 *
 * A symbolic link is archived *as a link*: its header records where it points,
 * and nothing at the other end is opened, whether it was named on the command
 * line or found inside a directory. Following it would copy files the user
 * never named into the archive (CWE-59), and a link back up the tree would
 * recurse for ever. This is GNU tar's default.
 *
 * The archive format:
 *     [header1][data1...][header2][data2...][zero][zero]
 *
 * @param files     List of file/directory paths to archive.
 * @param baseDir   Base directory to resolve relative paths from.
 * @param verbose   Whether to return file names for verbose output.
 * @returns         An object with the archive buffer and list of archived names.
 * @throws          If a name or link target does not fit a header unchanged.
 *
 * @example
 * ```ts
 * const result = createArchive(["hello.txt", "subdir"], "/tmp");
 * fs.writeFileSync("archive.tar", result.buffer);
 * ```
 */
export function createArchive(
  files: string[],
  baseDir: string,
  verbose: boolean = false
): { buffer: Buffer; entries: string[] } {
  const blocks: Buffer[] = [];
  const entries: string[] = [];

  function addFile(filePath: string, archiveName: string): void {
    // Joined as text: `path.resolve` would turn `l/..` into "." even when
    // `l` is a link into another directory (#24031). Trailing slashes are
    // dropped, as GNU tar does, so that `link/` is archived as the link.
    let end = filePath.length;
    while (end > 1 && filePath[end - 1] === "/") end--;
    const fullPath = joinPath(baseDir, filePath.slice(0, end));
    // lstat, not stat: ask about this entry, not about what it points to.
    const stat = fs.lstatSync(fullPath);

    if (stat.isSymbolicLink()) {
      const linkname = faithfulName(fs.readlinkSync(fullPath));
      assertFitsHeader(archiveName, "a file name");
      assertFitsHeader(linkname, "a link target");

      blocks.push(createHeaderBlock({
        name: archiveName,
        mode: stat.mode & 0o7777,
        uid: stat.uid,
        gid: stat.gid,
        size: 0,
        mtime: Math.floor(stat.mtimeMs / 1000),
        typeflag: TYPE_SYMLINK,
        linkname,
      }));
      entries.push(archiveName);
    } else if (stat.isDirectory()) {
      // Add directory entry.
      const dirName = archiveName.endsWith("/") ? archiveName : archiveName + "/";
      assertFitsHeader(dirName, "a file name");
      const header: TarHeader = {
        name: dirName,
        mode: stat.mode & 0o7777,
        uid: stat.uid,
        gid: stat.gid,
        size: 0,
        mtime: Math.floor(stat.mtimeMs / 1000),
        typeflag: TYPE_DIRECTORY,
        linkname: "",
      };

      blocks.push(createHeaderBlock(header));
      entries.push(dirName);

      // Recurse into directory contents.
      const contents = fs.readdirSync(fullPath).sort();
      // Before any of them is looked at: a name that did not decode would be
      // read as its look-alike. The archive is not yet written (#24028).
      const lossy = contents.find(isLossy);
      if (lossy !== undefined) faithfulName(joinPath(filePath, lossy));
      for (const child of contents) {
        addFile(joinPath(filePath, child), dirName + child);
      }
    } else if (stat.isFile()) {
      // Add file entry.
      assertFitsHeader(archiveName, "a file name");
      const content = readWithoutFollowing(fullPath);

      const header: TarHeader = {
        name: archiveName,
        mode: stat.mode & 0o7777,
        uid: stat.uid,
        gid: stat.gid,
        size: content.length,
        mtime: Math.floor(stat.mtimeMs / 1000),
        typeflag: TYPE_FILE,
        linkname: "",
      };

      blocks.push(createHeaderBlock(header));

      // Add data blocks, padded to 512-byte boundary.
      if (content.length > 0) {
        const paddedSize = Math.ceil(content.length / BLOCK_SIZE) * BLOCK_SIZE;
        const paddedContent = Buffer.alloc(paddedSize, 0);
        content.copy(paddedContent);
        blocks.push(paddedContent);
      }

      entries.push(archiveName);
    }
  }

  for (const file of files) {
    addFile(file, file);
  }

  // Add two zero blocks as end-of-archive marker.
  blocks.push(Buffer.alloc(BLOCK_SIZE, 0));
  blocks.push(Buffer.alloc(BLOCK_SIZE, 0));

  return {
    buffer: Buffer.concat(blocks),
    entries,
  };
}

// ---------------------------------------------------------------------------
// Business Logic: Walk an archive, header by header.
// ---------------------------------------------------------------------------

/** Entry types after which no data is stored, whatever the size field says. */
const NO_DATA_TYPES = new Set(["1", "2", "3", "4", "5", "6"]);

const nonZero = (bytes: Buffer): boolean => bytes.some((byte) => byte !== 0);

/**
 * Each entry's header and data, in order. Listing and extraction both walk
 * the archive with this, so they agree on where the headers are.
 *
 * An archive ends with two zero blocks, after which anything may follow. It
 * may also just stop between entries. A single zero block with something
 * other than zeros after it is not an end.
 *
 * @throws  At the first thing that does not add up, before yielding it.
 */
function* members(archiveData: Buffer): Generator<{ header: TarHeader; data: Buffer }> {
  let offset = 0;
  while (offset < archiveData.length) {
    const block = archiveData.subarray(offset, offset + BLOCK_SIZE);
    const at = `header at byte ${offset}`;
    if (block.length < BLOCK_SIZE) {
      if (nonZero(block)) throw new Error(`${at}: the archive ends inside a header`);
      return;
    }
    let header: TarHeader | null;
    try {
      header = parseHeaderBlock(block);
    } catch (err: unknown) {
      throw new Error(`${at}: ${(err as Error).message}`);
    }
    offset += BLOCK_SIZE;
    if (header === null) {
      if (nonZero(archiveData.subarray(offset, offset + BLOCK_SIZE))) {
        throw new Error(`${at}: a lone zero block is followed by more data`);
      }
      return;
    }
    const { size, typeflag } = header;
    if (size > 0 && NO_DATA_TYPES.has(typeflag)) {
      throw new Error(`${at}: a size on an entry of type ${quoteaf(typeflag)}, which has no data`);
    }
    if (size > archiveData.length - offset) {
      throw new Error(`${at}: the size, ${size}, is larger than what is left of the archive`);
    }
    yield { header, data: archiveData.subarray(offset, offset + size) };
    offset += Math.ceil(size / BLOCK_SIZE) * BLOCK_SIZE;
  }
}

// ---------------------------------------------------------------------------
// Extension headers.
// ---------------------------------------------------------------------------
//
// GNU and pax archives give a long name in an extra entry *before* the file,
// whose own name field then holds a shortened one. This tool reads none of
// them (#23044). Extraction refuses them by their type. Listing must not print
// a shortened name as if it were real, and does not try to tell from a
// header's contents what it replaces: programs differ in what they accept
// (GNU takes extra blanks inside a pax record), and a name wrongly shown is
// worse than one withheld.
//
//     type      what it is                      names not listed
//     --------  ------------------------------  -----------------
//     L, K      GNU long name, long link name   the next entry's
//     x, X      pax, for one entry              all later ones
//     g         pax, for the rest               all later ones
//
// A pax header can also give the next entry's size, which says where every
// later header is. Unread, it leaves file data looking like headers, so after
// any pax header the listing stops.

const EXTENSION_TYPES = new Set(["L", "K", "x", "X", "g"]);

// ---------------------------------------------------------------------------
// Business Logic: List archive contents.
// ---------------------------------------------------------------------------

/**
 * List the entries in a tar archive.
 *
 * Reads through the archive headers without extracting any files.
 *
 * @param archiveData  The raw archive buffer.
 * @returns            Array of TarHeader objects for each entry. One whose
 *                     `problem` is set must not be taken at its name.
 *
 * @example
 * ```ts
 * const data = fs.readFileSync("archive.tar");
 * const entries = listArchive(data);
 * for (const entry of entries) {
 *   console.log(entry.name);
 * }
 * ```
 */
export function listArchive(archiveData: Buffer): TarHeader[] {
  const entries: TarHeader[] = [];
  /** An extension header replaces the name of the next entry. */
  let replaced = false;

  try {
    for (const { header } of members(archiveData)) {
      entries.push(header);

      if (EXTENSION_TYPES.has(header.typeflag)) {
        const type = quoteaf(header.typeflag);
        if (header.typeflag !== "L" && header.typeflag !== "K") {
          header.problem = `pax headers are not supported (${type}); the rest of the listing is not shown`;
          break;
        }
        header.problem = `unsupported extension header ${type}; the entry after it is not listed`;
        replaced = true;
      } else if (replaced) {
        header.problem = "not listing an entry whose name is in an unsupported header";
        replaced = false;
      }
    }
  } catch (err: unknown) {
    // Stands for the header that could not be taken: it has no fields.
    entries.push({
      name: "", mode: 0, uid: 0, gid: 0, size: 0, mtime: 0, typeflag: "", linkname: "",
      problem: `${(err as Error).message}; the listing stops here`,
    });
  }

  return entries;
}

// ---------------------------------------------------------------------------
// Business Logic: Extract archive contents.
// ---------------------------------------------------------------------------

/**
 * Strip leading path components from a file name.
 *
 *     stripComponents("a/b/c/file.txt", 2) => "c/file.txt"
 *     stripComponents("file.txt", 1)       => ""  (stripped away entirely)
 *
 * @param name   The original file name.
 * @param count  Number of leading components to strip.
 * @returns      The stripped name.
 */
export function stripPathComponents(name: string, count: number): string {
  if (count <= 0) return name;
  const parts = name.split("/").filter(p => p.length > 0);
  if (count >= parts.length) return "";
  return parts.slice(count).join("/");
}

/** Answers the safety checks' one filesystem question using `lstat`. */
const nodeInspector: PathInspector = {
  kindOf(filePath) {
    try {
      return fs.lstatSync(filePath).isSymbolicLink() ? "symlink" : "other";
    } catch (err: unknown) {
      const code = (err as NodeJS.ErrnoException).code;
      if (code === "ENOENT" || code === "ENOTDIR") return "missing";
      throw err; // If we cannot look, we must not write.
    }
  },
};

/**
 * The permission bits an archive may set: read, write, execute. The setuid,
 * setgid and sticky bits (07000) are dropped, because an archive must not be
 * able to plant a program that runs as whoever extracted it (CWE-732).
 */
const PERMISSION_MASK = 0o777;

/** Remove whatever non-directory is at this path. */
function removeExisting(filePath: string): void {
  try {
    if (!fs.lstatSync(filePath).isDirectory()) fs.unlinkSync(filePath);
  } catch (err: unknown) {
    if ((err as NodeJS.ErrnoException).code !== "ENOENT") throw err;
  }
}

/**
 * Create a file afresh; never write into something that is already there.
 *
 * Opening an existing path for writing reaches whatever it names. A hard link
 * shares its contents with a file elsewhere, so truncating it damages that
 * file; a FIFO makes `open` wait for a reader. So the old name is removed
 * first, and `O_EXCL` insists that this call creates the new file.
 * `O_NOFOLLOW` additionally refuses a symbolic link (Windows has no such
 * flag, hence the `?? 0`).
 *
 * The file is *born* with the archive's permission bits, less the umask, so a
 * private key is never readable by others, not even briefly. With
 * `exactMode`, the umask is then undone through the open descriptor (`chmod`
 * on a path would follow a link).
 */
function writeNewFile(filePath: string, data: Buffer, mode: number, exactMode: boolean): void {
  removeExisting(filePath);
  const { O_WRONLY, O_CREAT, O_EXCL, O_NOFOLLOW } = fs.constants;
  const fd = fs.openSync(filePath, O_WRONLY | O_CREAT | O_EXCL | (O_NOFOLLOW ?? 0), mode);
  try {
    fs.writeFileSync(fd, data);
    if (exactMode) {
      try {
        fs.fchmodSync(fd, mode);
      } catch {
        // Ignore permission errors.
      }
    }
  } finally {
    fs.closeSync(fd);
  }
}

/**
 * Extract files from a tar archive.
 *
 * Reads through the archive, creating directories and writing files
 * to the specified output directory.
 *
 * The archive is untrusted, so extraction happens in two passes:
 *
 *     pass 1  read every header, check every selected entry   (no writes)
 *     pass 2  create directories and write files
 *
 * One unsafe entry therefore rejects the whole archive, leaving the output
 * directory untouched. The rules are in `tar-safety.ts`. Ordinary filesystem
 * errors in pass 2 (a file where a directory is needed, a full disk) stop the
 * run part way: what was already written stays.
 *
 * @param archiveData   The raw archive buffer.
 * @param outputDir     Directory to extract files into.
 * @param opts          Extraction options.
 * @returns             Array of extracted file names.
 * @throws              If any entry is not a regular file or directory, or a
 *                      selected entry has an unsafe name or would be written
 *                      through a symbolic link.
 *
 * @example
 * ```ts
 * const data = fs.readFileSync("archive.tar");
 * const extracted = extractArchive(data, "/tmp/output", {
 *   preservePermissions: false,
 *   keepOldFiles: false,
 *   stripComponents: 0,
 *   verbose: false,
 *   filterFiles: [],
 * });
 * ```
 */
export function extractArchive(
  archiveData: Buffer,
  outputDir: string,
  opts: {
    preservePermissions: boolean;
    keepOldFiles: boolean;
    stripComponents: number;
    verbose: boolean;
    filterFiles: string[];
  }
): string[] {
  const extracted: string[] = [];
  const planned: Array<{
    name: string;
    fullPath: string;
    isDirectory: boolean;
    mode: number;
    data: Buffer | null;
  }> = [];
  // Resolve links in the output directory itself once; every entry is then
  // judged against the real location. The name reaches libc unnormalised, so
  // `-C l/..` is the parent of where `l` leads, as for the kernel (#24031).
  // It need not exist yet. libc follows the links on the names' own bytes and
  // a name that is not UTF-8 is refused (#24007).
  const absolute = path.isAbsolute(outputDir)
    ? outputDir
    : joinPath(faithfulName(fs.realpathSync.native(".")), outputDir);
  const root = resolveAllowingMissing(absolute, "strict");

  // A header that cannot be taken throws here, so nothing has been written.
  for (const { header, data: stored } of members(archiveData)) {
    const data = header.size > 0 ? stored : null;

    // A name that did not decode would be written as some other name. Like
    // the type, it is checked for every entry, selected or not (#24028).
    faithfulName(header.name);

    // Checked before stripping and filtering, so that no entry of another
    // type is silently skipped.
    assertAllowedType(header.typeflag, header.name);
    // A name that cannot be read whole refuses the archive too.
    if (header.problem !== undefined) throw new Error(header.problem);

    // Apply strip-components.
    let name = header.name;
    if (opts.stripComponents > 0) {
      name = stripPathComponents(name, opts.stripComponents);
      if (name === "") continue; // Name was stripped away entirely.
    }

    // Apply file filter (if specific files were requested).
    if (opts.filterFiles.length > 0) {
      const matches = opts.filterFiles.some(f =>
        name === f || name.startsWith(f + "/") || f === name.replace(/\/$/, "")
      );
      if (!matches) continue;
    }

    // Check both spellings: stripping must neither hide a hostile name
    // ("/abs" -> "abs") nor create one ("a/C:x" -> "C:x").
    assertSafeName(header.name);
    assertSafeName(name);

    const isDirectory = header.typeflag === TYPE_DIRECTORY || name.endsWith("/");
    const fullPath = resolveInside(root, name, isDirectory);
    assertNoSymlink(root, fullPath, nodeInspector, name);

    planned.push({ name, fullPath, isDirectory, mode: header.mode, data });
  }

  // Pass 2: everything has been checked, so write.
  for (const { name, fullPath, isDirectory, mode, data } of planned) {
    // Create the file or directory.
    if (isDirectory) {
      fs.mkdirSync(fullPath, { recursive: true });
      // A "./" entry names the output directory, whose mode is the user's
      // business, not the archive's.
      if (opts.preservePermissions && fullPath !== root) {
        try {
          fs.chmodSync(fullPath, mode & PERMISSION_MASK);
        } catch {
          // Ignore permission errors.
        }
      }
    } else {
      // Regular file.
      if (opts.keepOldFiles && fs.existsSync(fullPath)) {
        // Skip existing files.
        extracted.push(name);
        continue;
      }

      // Ensure parent directory exists.
      const parentDir = path.dirname(fullPath);
      fs.mkdirSync(parentDir, { recursive: true });

      writeNewFile(
        fullPath,
        data || Buffer.alloc(0),
        mode & PERMISSION_MASK,
        opts.preservePermissions
      );
    }

    extracted.push(name);
  }

  return extracted;
}

// ---------------------------------------------------------------------------
// Options that tar.json accepts but this program does not implement.
// ---------------------------------------------------------------------------

/**
 * Flag id to spelling. Ignoring one of these would do something other than
 * what was asked: `--exclude` would archive the very file it named, `-z`
 * would write an uncompressed archive, `-h` would not follow links.
 */
const UNIMPLEMENTED_FLAGS: ReadonlyArray<[string, string]> = [
  ["append", "-r/--append"],
  ["update", "-u/--update"],
  ["gzip", "-z/--gzip"],
  ["bzip2", "-j/--bzip2"],
  ["xz", "-J/--xz"],
  ["dereference", "-h/--dereference"],
  ["exclude", "--exclude"],
  ["wildcards", "--wildcards"],
];

/**
 * The absolute directory to archive from, or extract into.
 *
 * An absolute `-C` needs no working directory. Anything else is built on it,
 * and is refused if its name was not decoded faithfully (#24007).
 */
function baseDirectory(directory: string | null, cwd: () => string): string {
  if (directory && path.isAbsolute(directory)) return directory;
  const here = workingDirectory(cwd);
  return directory ? joinPath(here, directory) : here;
}

// ---------------------------------------------------------------------------
// Main: parse args via CLI Builder, then run tar.
// ---------------------------------------------------------------------------

export function run(host: ToolHost): void {
  let result;

  try {
    const parser = new Parser(SPEC_FILE, host.argv);
    result = parser.parse();
  } catch (err: unknown) {
    if (err && typeof err === "object" && "errors" in err) {
      const errors = (err as { errors: Array<{ message: string }> }).errors;
      for (const error of errors) {
        host.stderr.write(`tar: ${error.message}\n`);
      }
      host.exit(2);
    }
    throw err;
  }

  if ("text" in result) {
    host.stdout.write(result.text + "\n");
    host.exit(0);
  }

  if ("version" in result && !("flags" in result)) {
    host.stdout.write(result.version + "\n");
    host.exit(0);
  }

  // The accessors know this is a real invocation; the compiler cannot.
  const flags = flagValues(result);
  const args = operands(result);

  for (const [id, spelling] of UNIMPLEMENTED_FLAGS) {
    const value = flags[id];
    // A repeatable flag that was not given is an empty list.
    if (Array.isArray(value) ? value.length > 0 : value) {
      host.stderr.write(`tar: ${spelling} is not supported\n`);
      host.exit(2);
    }
  }

  // Determine operation.
  let operation: "create" | "extract" | "list";
  if (flags.create) operation = "create";
  else if (flags.extract) operation = "extract";
  else if (flags.list) operation = "list";
  else {
    host.stderr.write("tar: You must specify one of -c, -x, or -t\n");
    host.exit(2);
    return;
  }

  const archiveFile = (flags.file as string) || null;
  const directory = (flags.directory as string) || null;
  const verbose = flags.verbose || false;
  const files = (
    Array.isArray(args.files) ? args.files : args.files ? [args.files] : []
  ) as string[];

  try {
    switch (operation) {
      case "create": {
        const baseDir = baseDirectory(directory, host.cwd);
        const result = createArchive(files, baseDir, verbose as boolean);
        if (archiveFile) {
          fs.writeFileSync(archiveFile, result.buffer);
        } else {
          host.stdout.write(result.buffer);
        }
        if (verbose) {
          for (const entry of result.entries) {
            host.stderr.write(cEscape(entry) + "\n");
          }
        }
        break;
      }

      case "list": {
        const data = archiveFile
          ? readInput(archiveFile, { max: host.limits?.maxInput })
          : host.readDevStdin();
        const entries = listArchive(data);
        for (const entry of entries) {
          // Not listed: the text would be piped on as some other name.
          if (entry.problem !== undefined) {
            host.stderr.write(`tar: ${entry.problem}\n`);
            host.exitCode = 2;
            continue;
          }
          if (isLossy(entry.name)) {
            host.stderr.write(`tar: ${lossyNameMessage(entry.name)}\n`);
            host.exitCode = 2;
            continue;
          }
          if (verbose) {
            const modeStr = (entry.mode & 0o7777).toString(8).padStart(4, "0");
            const sizeStr = entry.size.toString().padStart(7, " ");
            host.stdout.write(`${modeStr} ${entry.uid}/${entry.gid} ${sizeStr} ${cEscape(entry.name)}\n`);
          } else {
            host.stdout.write(cEscape(entry.name) + "\n");
          }
        }
        break;
      }

      case "extract": {
        const outputDir = baseDirectory(directory, host.cwd);
        const data = archiveFile
          ? readInput(archiveFile, { max: host.limits?.maxInput })
          : host.readDevStdin();
        const extracted = extractArchive(data, outputDir, {
          preservePermissions: flags.preserve_permissions || false,
          keepOldFiles: flags.keep_old_files || false,
          stripComponents: (flags.strip_components as number) || 0,
          verbose: verbose as boolean,
          filterFiles: files,
        });
        if (verbose) {
          for (const name of extracted) {
            host.stderr.write(cEscape(name) + "\n");
          }
        }
        break;
      }
    }
  } catch (err: unknown) {
    if (err instanceof Error) {
      host.stderr.write(`tar: ${failure(err)}\n`);
    }
    host.exit(2);
  }
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

// Run only when this file is the program: decided by the command line, never
// by the environment (see `isEntry`). An import does nothing.
runAsTool(import.meta.url, run);
