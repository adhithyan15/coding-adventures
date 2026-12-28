/**
 * copy-tree -- the one recursive copier, shared by cp and by mv across devices.
 *
 * It walks two held directories in step, so nothing it reads or writes can be
 * redirected by a link that appears part way through:
 *
 *     source Dir ──list──> entry ──lstat──> file    open, compare, write
 *     target Dir                            dir     mkdir, open, recurse
 *                                           link    copy the link's text
 *                                           other   refuse
 *
 * Nothing here removes a directory. The only removals are of a single
 * non-directory entry that is about to be replaced (-f, or a link).
 *
 * @module copy-tree
 */

import { type Dir, type File, type Info, type Pinned, hasCode, identity, referent, sameFile, using } from "./safe-fs.js";
import { quoteaf } from "./quote.js";

export interface CopyPolicy {
  force: boolean;
  noClobber: boolean;
  update: boolean;
  /** Keep owner, mode and times exactly, as a move must. */
  preserve: boolean;
  /** The effective user: a directory we make must turn out to be theirs. */
  euid: number;
  /** Everything must be new: nothing existing is opened or merged into. */
  exclusive: boolean;
  umask: number;
}

export interface CopyRun {
  readonly policy: CopyPolicy;
  /** Files this run wrote: a later operand must not overwrite them. */
  readonly written: Set<string>;
  /** Source objects copied, so that mv removes those and nothing else. */
  readonly copied: Set<string>;
  /** Source directories that must not be entered (the destination). */
  readonly forbidden: Set<string>;
}

export function newRun(policy: CopyPolicy): CopyRun {
  return { policy, written: new Set(), copied: new Set(), forbidden: new Set() };
}

/** One entry to copy: where it is, where it goes, and how to speak of it. */
export interface Entry {
  from: Dir;
  fromName: string;
  to: Dir;
  toName: string;
  /** As the user would write them, for messages. */
  label: string;
  toLabel: string;
  /** Follow a source link (cp without -R). */
  follow: boolean;
}

const join = (dir: string, name: string): string => (dir.endsWith("/") ? dir + name : `${dir}/${name}`);

/** May this existing destination be replaced? false means "skip quietly". */
function mayReplace(run: CopyRun, source: Info, target: Info, entry: Entry): boolean {
  if (sameFile(source, target)) {
    throw new Error(`${quoteaf(entry.label)} and ${quoteaf(entry.toLabel)} are the same file`);
  }
  if (run.policy.noClobber) return false;
  if (run.written.has(identity(target))) {
    throw new Error(`will not overwrite just-created ${quoteaf(entry.toLabel)} with ${quoteaf(entry.label)}`);
  }
  return !(run.policy.update && target.mtimeNs >= source.mtimeNs);
}

/** Copy one entry, and all below it if it is a directory. */
export function copyEntry(run: CopyRun, entry: Entry): void {
  const { from, fromName, follow } = entry;
  const info = follow ? from.stat(fromName) : from.lstat(fromName);
  if (info === null) throw new Error(`cannot stat ${quoteaf(entry.label)}: No such file or directory`);
  if (info.kind === "dir") copyDirectory(run, info, entry);
  else if (info.kind === "symlink") copyLink(run, info, entry);
  else if (info.kind === "file") copyContents(run, entry);
  else throw new Error(`${quoteaf(entry.label)} is not a regular file, directory or link`);
}

function copyContents(run: CopyRun, entry: Entry): void {
  const { to, toName } = entry;
  using(entry.from.openRead(entry.fromName, entry.follow), (source) => {
    // Ask the open file, not the name: this is what will be read.
    const info = source.info();
    if (info.kind !== "file") throw new Error(`${quoteaf(entry.label)} is not a regular file`);
    const existing = to.lstat(toName);
    if (existing !== null) {
      if (run.policy.exclusive) throw new Error(`${quoteaf(entry.toLabel)} already exists`);
      // `stat` too: a destination link may lead back to the source.
      if (sameFile(info, to.stat(toName))) mayReplace(run, info, info, entry);
      if (!mayReplace(run, info, existing, entry)) return;
      if (existing.kind === "symlink") {
        throw new Error(`not writing through symbolic link ${quoteaf(entry.toLabel)}`);
      }
      if (existing.kind !== "file") {
        throw new Error(`cannot overwrite ${quoteaf(entry.toLabel)}: not a regular file`);
      }
    }
    writeFile(run, source, info, entry);
  });
}

function writeFile(run: CopyRun, source: File, info: Info, entry: Entry): void {
  const { to, toName } = entry;
  let opened;
  try {
    opened = to.openWrite(toName, run.policy.exclusive);
  } catch (err) {
    if (!run.policy.force || !hasCode(err, "EACCES", "EPERM")) throw err;
    to.unlink(toName);
    opened = to.openWrite(toName, run.policy.exclusive);
  }
  const { file, created } = opened;
  using(file, () => {
    // The last word on "same file": compare the two *open* files, and only
    // then truncate. Nothing can change between this check and the write.
    const target = file.info();
    if (sameFile(info, target)) {
      throw new Error(`${quoteaf(entry.label)} and ${quoteaf(entry.toLabel)} are the same file`);
    }
    if (target.kind !== "file") {
      throw new Error(`cannot overwrite ${quoteaf(entry.toLabel)}: not a regular file`);
    }
    // -n and -u again, about the file actually opened: it may have appeared
    // or changed since the look by name.
    if (!created && !mayReplace(run, info, target, entry)) return;
    file.truncate();
    const buffer = new Uint8Array(65536);
    for (let n = source.read(buffer); n > 0; n = source.read(buffer)) file.write(buffer.subarray(0, n));
    run.written.add(identity(target));
    run.copied.add(identity(info));
    if (run.policy.preserve) preserve(file, info);
    else if (created) file.chmod(info.mode & 0o777 & ~run.policy.umask);
  });
}

/**
 * Give the copy the original's owner, mode and times. If the owner cannot be
 * kept (we are not root), the set-id bits are dropped: a set-uid file must not
 * silently become set-uid *to whoever ran mv*.
 */
function preserve(held: Pick<File, "chown" | "chmod" | "setTimes">, info: Info): void {
  let mode = info.mode;
  try {
    held.chown(info.uid, info.gid);
  } catch (err) {
    if (!hasCode(err, "EPERM", "EINVAL")) throw err;
    mode &= 0o1777;
  }
  held.chmod(mode);
  held.setTimes(info.atimeNs, info.mtimeNs);
}

function copyLink(run: CopyRun, info: Info, entry: Entry): void {
  const { to, toName } = entry;
  const existing = to.lstat(toName);
  if (existing !== null) {
    if (run.policy.exclusive) throw new Error(`${quoteaf(entry.toLabel)} already exists`);
    const pointedAt = referent(entry.from, entry.fromName);
    if (sameFile(pointedAt, existing)) mayReplace(run, existing, existing, entry); // throws
    if (!mayReplace(run, info, existing, entry)) return;
    if (existing.kind === "dir") {
      throw new Error(`cannot overwrite directory ${quoteaf(entry.toLabel)} with non-directory`);
    }
    to.unlink(toName);
  }
  // The text is copied unchanged, so a relative link stays relative.
  to.symlink(entry.from.readlink(entry.fromName), toName);
  const made = to.lstat(toName)!;
  if (run.policy.preserve) {
    try {
      to.chownLink(toName, info.uid, info.gid);
    } catch (err) {
      if (!hasCode(err, "EPERM", "EINVAL")) throw err;
    }
  }
  run.written.add(identity(made));
  run.copied.add(identity(info));
}

function copyDirectory(run: CopyRun, info: Info, entry: Entry): void {
  if (run.forbidden.has(identity(info))) {
    throw new Error(`cannot copy a directory, ${quoteaf(entry.label)}, into itself`);
  }
  // "." means "merge into the destination directory itself".
  const existing = entry.toName === "." ? entry.to.info() : entry.to.lstat(entry.toName);
  if (existing !== null && existing.kind !== "dir") {
    throw new Error(`cannot overwrite non-directory ${quoteaf(entry.toLabel)} with directory ${quoteaf(entry.label)}`);
  }
  if (sameFile(info, existing)) {
    throw new Error(`${quoteaf(entry.label)} and ${quoteaf(entry.toLabel)} are the same file`);
  }
  const creating = run.policy.exclusive || existing === null;
  if (creating) entry.to.mkdir(entry.toName, 0o700);

  using(entry.from.pin(entry.fromName, entry.follow), (held) =>
    using(held.openDir(), (from) =>
      using(entry.to.pin(entry.toName, false), (made) => {
        if (creating) claim(run.policy.euid, made, entry.toLabel);
        using(made.openDir(), (to) => {
          if (creating && to.list().length !== 0) throw tampered(entry.toLabel);
          run.forbidden.add(identity(to.info()));
          for (const name of from.list()) {
            copyEntry(run, {
              from,
              fromName: name,
              to,
              toName: name,
              label: join(entry.label, name),
              toLabel: join(entry.toLabel, name),
              follow: false,
            });
          }
          run.copied.add(identity(info));
          // Permissions last (a read-only source must not stop us filling the
          // copy), and through the handle that was filled, not by name.
          if (run.policy.preserve) preserve(made, info);
          else if (creating) {
            // Keep a set-group-ID bit the new directory inherited.
            const inherited = made.info().mode & 0o2000;
            made.chmod((info.mode & 0o777 & ~run.policy.umask) | inherited);
          }
        });
      }),
    ),
  );
}

const tampered = (label: string): Error =>
  new Error(`new directory ${quoteaf(label)} was tampered with, or cannot be private here`);

/**
 * `mkdir` gave a name, not a handle. Another writer of the parent could have
 * put a different directory there before we took hold, so check that what we
 * hold is as we would have made it: ours and closed to others. Only then is it
 * opened up to us (a umask may have taken our own read or search bit), and
 * the caller checks that it is empty before filling it.
 */
function claim(euid: number, made: Pinned, label: string): void {
  // The kind comes first: the name may by now hold a swapped-in file, and a
  // chmod would change *that* file's mode before anything else failed.
  const { kind, uid, mode } = made.info();
  if (kind !== "dir" || uid !== euid || (mode & 0o077) !== 0) throw tampered(label);
  made.chmod(0o700 | (mode & 0o2000));
}
