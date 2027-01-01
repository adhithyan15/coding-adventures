//! The real file system, clock and process runner. This is the only module
//! that touches ambient authority, and only `main.rs` constructs it.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gallery_corpus::{check_name, ByteStore, StoreError};
use image_oracle_process::{
    ProcessOutput, ProcessRequest, ProcessRunner, RunError, Tool, MAX_STDERR_BYTES,
};

use crate::app::{Clock, GalleryStore};
use crate::cli::{Host, ToolPaths};

fn store_error(error: &std::io::Error) -> StoreError {
    if error.kind() == std::io::ErrorKind::NotFound {
        StoreError::NotFound
    } else {
        StoreError::Io
    }
}

/// Reads at most `max_len + 1` bytes: enough to know the input is too long,
/// without buffering the rest of it.
pub fn read_capped(reader: impl Read, max_len: usize) -> io::Result<Vec<u8>> {
    let limit = u64::try_from(max_len).unwrap_or(u64::MAX).saturating_add(1);
    let mut bytes = Vec::new();
    reader.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// `O_NONBLOCK`, so that opening a pipe returns at once. The standard library
/// does not name it, and this repository's programs may not link `libc`.
#[cfg(any(target_os = "linux", target_os = "android"))]
const O_NONBLOCK: i32 = 0o4000;
#[cfg(all(unix, not(any(target_os = "linux", target_os = "android"))))]
const O_NONBLOCK: i32 = 0x4;

/// Opens for reading without ever blocking on a pipe or device that was
/// swapped in after the caller looked.
pub fn open_for_read(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(O_NONBLOCK);
    }
    options.open(path)
}

/// Reads a **regular file**, at most `max_len` bytes, opening it with `open`
/// (production code passes [`open_for_read`]).
///
/// The check before opening refuses links, pipes and devices. On Unix the
/// opened handle is then compared with what was checked, so swapping the file
/// for a link in between is refused too.
pub fn read_regular_with(
    path: &Path,
    max_len: usize,
    open: &dyn Fn(&Path) -> io::Result<fs::File>,
) -> Result<Vec<u8>, StoreError> {
    let before = fs::symlink_metadata(path).map_err(|e| store_error(&e))?;
    if !before.file_type().is_file() {
        return Err(StoreError::BadName);
    }
    let file = open(path).map_err(|e| store_error(&e))?;
    let opened = file.metadata().map_err(|e| store_error(&e))?;
    if !same_file(&before, &opened) {
        return Err(StoreError::BadName);
    }
    let bytes = read_capped(file, max_len).map_err(|e| store_error(&e))?;
    if bytes.len() > max_len {
        return Err(StoreError::TooLarge { limit: max_len });
    }
    Ok(bytes)
}

fn read_regular(path: &Path, max_len: usize) -> Result<Vec<u8>, StoreError> {
    read_regular_with(path, max_len, &open_for_read)
}

/// Writes a file that must not exist yet. `create_new` fails on any file or
/// link already there, including one planted a moment ago, so nothing is
/// written through it.
pub fn create_exclusive(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(unix)]
fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

#[cfg(not(unix))]
fn same_file(_: &fs::Metadata, b: &fs::Metadata) -> bool {
    b.is_file()
}

/// One directory as a store. Names cannot leave it, neither by `..` (refused
/// by [`check_name`]) nor through a linked subdirectory.
///
/// **Residual race.** The standard library cannot open relative to a directory
/// handle, and this program may not use `unsafe` or `libc`, so the parent is
/// checked by path and then used by path. Someone who can already write inside
/// the gallery directory could swap a subdirectory for a link in between. The
/// program itself writes no subdirectories; do not point it at a directory
/// that other users can write.
#[derive(Clone, Debug)]
pub struct DirStore {
    root: PathBuf,
}

impl DirStore {
    /// A store over `root`.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn resolve(&self, name: &str) -> Result<PathBuf, StoreError> {
        check_name(name)?;
        let path = self.root.join(name);
        let root = fs::canonicalize(&self.root).map_err(|e| store_error(&e))?;
        let parent = path.parent().ok_or(StoreError::BadName)?;
        let parent = fs::canonicalize(parent).map_err(|e| store_error(&e))?;
        if parent.starts_with(root) {
            Ok(path)
        } else {
            Err(StoreError::BadName)
        }
    }
}

impl ByteStore for DirStore {
    fn read(&self, name: &str, max_len: usize) -> Result<Vec<u8>, StoreError> {
        read_regular(&self.resolve(name)?, max_len)
    }
}

impl GalleryStore for DirStore {
    /// Writes a new temporary file and renames it over `name`, so a reader
    /// sees the old item or the new one, and a link planted at either name is
    /// replaced, not followed.
    fn write(&mut self, name: &str, bytes: &[u8]) -> Result<(), StoreError> {
        let path = self.resolve(name)?;
        let temporary = self.resolve(&format!("{name}.tmp"))?;
        if fs::symlink_metadata(&temporary).is_ok() {
            fs::remove_file(&temporary).map_err(|e| store_error(&e))?;
        }
        create_exclusive(&temporary, bytes)
            .and_then(|()| fs::rename(&temporary, &path))
            .map_err(|e| store_error(&e))
    }

    fn read(&self, name: &str, max_len: usize) -> Result<Vec<u8>, StoreError> {
        ByteStore::read(self, name, max_len)
    }

    fn list(&self, max: usize) -> Result<Vec<String>, StoreError> {
        let mut names = Vec::new();
        for entry in fs::read_dir(&self.root).map_err(|e| store_error(&e))? {
            let entry = entry.map_err(|e| store_error(&e))?;
            if names.len() >= max {
                return Err(StoreError::TooLarge { limit: max });
            }
            // Files that are not ours (names we would never write) are ignored.
            if let Ok(name) = entry.file_name().into_string() {
                if check_name(&name).is_ok() {
                    names.push(name);
                }
            }
        }
        names.sort();
        Ok(names)
    }
}

/// Waits for a child by polling it: `poll` asks whether it has finished and
/// `expired` whether there is any time left. Both are passed in, so a failing
/// wait can be tested without a failing operating system.
pub fn wait_for<S>(
    mut poll: impl FnMut() -> io::Result<Option<S>>,
    expired: impl Fn() -> bool,
) -> Result<S, RunError> {
    loop {
        match poll() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if !expired() => std::thread::sleep(Duration::from_millis(1)),
            Ok(None) => return Err(RunError::Timeout),
            Err(_) => return Err(RunError::Io),
        }
    }
}

/// Puts the two halves of a run together.
///
/// | program            | its output             | result  |
/// |--------------------|------------------------|---------|
/// | did not finish     | anything               | its error |
/// | finished           | not closed in time     | Timeout |
/// | finished           | could not be read      | Io      |
/// | finished           | read                   | both    |
///
/// No output in time means something still holds the pipe, even if the
/// program itself has exited.
pub fn settle<S>(
    status: Result<S, RunError>,
    collected: Result<io::Result<Vec<u8>>, RecvTimeoutError>,
) -> Result<(S, Vec<u8>), RunError> {
    let status = status?;
    let stdout = collected
        .map_err(|_| RunError::Timeout)?
        .map_err(|_| RunError::Io)?;
    Ok((status, stdout))
}

/// Reads at most `max_len + 1` bytes and then discards the rest, so that the
/// writer can finish.
pub fn collect(mut reader: impl Read, max_len: usize) -> io::Result<Vec<u8>> {
    let bytes = read_capped(&mut reader, max_len)?;
    io::copy(&mut reader, &mut io::sink())?;
    Ok(bytes)
}

/// Runs the decoders named on the command line. No shell, no search path, an
/// empty environment, bounded output and a deadline.
#[derive(Clone, Debug, Default)]
pub struct SystemRunner {
    tools: ToolPaths,
}

impl SystemRunner {
    /// A runner for these paths.
    pub fn new(tools: ToolPaths) -> Self {
        Self { tools }
    }
}

impl ProcessRunner for SystemRunner {
    fn run(&self, request: &ProcessRequest<'_>) -> Result<ProcessOutput, RunError> {
        // Only the fixed argument list of the tool is ever passed on: nothing
        // that came from a file or a user can become an option.
        if request.args != request.tool.args() {
            return Err(RunError::Spawn);
        }
        let program = match request.tool {
            Tool::Djpeg => &self.tools.djpeg,
            Tool::GifText => &self.tools.giftext,
            Tool::GifImage | Tool::GifAlpha => &self.tools.giftopnm,
            Tool::PngImage => &self.tools.pngtopam,
        };
        // A relative name would be looked up wherever we happen to be.
        let program = program
            .as_deref()
            .map(Path::new)
            .filter(|p| p.is_absolute())
            .ok_or(RunError::Spawn)?;
        let started = Instant::now();
        let deadline = Duration::from_millis(request.deadline_ms);
        let mut command = Command::new(program);
        command
            .args(request.args)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // Its own process group, so that whatever it starts can be stopped
        // with it.
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command.spawn().map_err(|_| RunError::Spawn)?;
        // Both pipes were asked for above, so each `Option` holds one.
        child.stdin.take().into_iter().for_each(|mut stdin| {
            let input = request.stdin.to_vec();
            // A program that stops reading early closes the pipe; its exit
            // status says what happened, so the write result is not needed.
            std::thread::spawn(move || stdin.write_all(&input).is_ok());
        });
        // Both outputs are read at once, so that neither pipe can fill up
        // and stall the program while we wait on the other.
        let (send, receive) = mpsc::channel();
        child.stdout.take().into_iter().for_each(|stdout| {
            let (send, max) = (send.clone(), request.max_stdout);
            std::thread::spawn(move || send.send(collect(stdout, max)).is_ok());
        });
        drop(send);
        let (send_errors, errors) = mpsc::channel();
        child.stderr.take().into_iter().for_each(|stderr| {
            let send = send_errors.clone();
            std::thread::spawn(move || send.send(collect(stderr, MAX_STDERR_BYTES)).is_ok());
        });
        drop(send_errors);
        let collected = receive.recv_timeout(deadline);
        let status = wait_for(|| child.try_wait(), || started.elapsed() >= deadline);
        let warnings = errors.recv_timeout(deadline.saturating_sub(started.elapsed()));
        let outcome = settle(status, collected).and_then(|(status, stdout)| {
            let (status, stderr) = settle(Ok(status), warnings)?;
            Ok((status, stdout, stderr))
        });
        let (status, stdout, stderr) = match outcome {
            Ok(done) => done,
            Err(error) => {
                stop(&mut child);
                return Err(error);
            }
        };
        if stdout.len() > request.max_stdout {
            return Err(RunError::OutputTooLarge);
        }
        Ok(ProcessOutput {
            status: status.code(),
            stdout,
            stderr,
        })
    }
}

/// Kills the program and everything in its process group. Best effort: the run
/// has already failed. The standard library cannot signal a group, so the
/// system's `kill` does it. A child that called `setsid` has left the group and
/// survives; the run still fails.
///
/// A residual window: if the tool has been reaped and only such an escapee
/// holds a pipe, the group has no members left, and the group kill could hit a
/// new group reusing the number, but only if the process-id space wrapped
/// within the deadline. That is accepted for a dogfood app.
fn stop(child: &mut Child) {
    #[cfg(unix)]
    {
        let group = format!("-{}", child.id());
        let _signalled = Command::new("/bin/kill")
            .args(["-KILL", "--", &group])
            .env_clear()
            .stderr(Stdio::null())
            .status()
            .is_ok();
    }
    let _stopped = child.kill().and_then(|()| child.wait()).is_ok();
}

/// The host of the real program.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemHost;

impl Clock for SystemHost {
    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
    }
}

impl Host for SystemHost {
    fn corpus(&self, dir: &str) -> Box<dyn ByteStore> {
        Box::new(DirStore::new(dir))
    }

    fn gallery(&self, dir: &str) -> Result<Box<dyn GalleryStore>, StoreError> {
        fs::create_dir_all(dir).map_err(|e| store_error(&e))?;
        Ok(Box::new(DirStore::new(dir)))
    }

    fn file(&self, path: &str, max_len: usize) -> Result<Vec<u8>, StoreError> {
        read_regular(Path::new(path), max_len)
    }

    fn runner(&self, tools: &ToolPaths) -> Box<dyn ProcessRunner> {
        Box::new(SystemRunner::new(tools.clone()))
    }
}
