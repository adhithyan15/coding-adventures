//! The real file system, clock and process runner. This is the only module
//! that touches ambient authority, and only `main.rs` constructs it.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gallery_corpus::{check_name, ByteStore, StoreError};
use image_oracle_process::{ProcessOutput, ProcessRequest, ProcessRunner, RunError, Tool};

use crate::app::{Clock, GalleryStore};
use crate::cli::{Host, ToolPaths};

fn store_error(error: &std::io::Error) -> StoreError {
    if error.kind() == std::io::ErrorKind::NotFound {
        StoreError::NotFound
    } else {
        StoreError::Io
    }
}

/// Reads a **regular file**, at most `max_len` bytes.
///
/// The check before opening refuses links, pipes and devices (opening a pipe
/// would block for ever). On Unix the opened handle is then compared with what
/// was checked, so swapping the file for a link in between is refused too.
fn read_regular(path: &Path, max_len: usize) -> Result<Vec<u8>, StoreError> {
    let before = fs::symlink_metadata(path).map_err(|e| store_error(&e))?;
    if !before.file_type().is_file() {
        return Err(StoreError::BadName);
    }
    let file = fs::File::open(path).map_err(|e| store_error(&e))?;
    let opened = file.metadata().map_err(|e| store_error(&e))?;
    if !same_file(&before, &opened) {
        return Err(StoreError::BadName);
    }
    let limit = u64::try_from(max_len).unwrap_or(u64::MAX).saturating_add(1);
    let mut bytes = Vec::new();
    file.take(limit)
        .read_to_end(&mut bytes)
        .map_err(|e| store_error(&e))?;
    if bytes.len() > max_len {
        return Err(StoreError::TooLarge { limit: max_len });
    }
    Ok(bytes)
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
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .and_then(|mut file| {
                file.write_all(bytes)?;
                file.sync_all()
            })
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
        let program = match request.tool {
            Tool::Djpeg => &self.tools.djpeg,
            Tool::GifText => &self.tools.giftext,
            Tool::GifImage | Tool::GifAlpha => &self.tools.giftopnm,
        };
        // A relative name would be looked up wherever we happen to be.
        let program = program
            .as_deref()
            .map(Path::new)
            .filter(|p| p.is_absolute())
            .ok_or(RunError::Spawn)?;
        let started = Instant::now();
        let deadline = Duration::from_millis(request.deadline_ms);
        let mut child = Command::new(program)
            .args(request.args)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| RunError::Spawn)?;
        if let Some(mut stdin) = child.stdin.take() {
            let input = request.stdin.to_vec();
            // A program that stops reading early closes the pipe; its exit
            // status says what happened, so the write result is not needed.
            std::thread::spawn(move || stdin.write_all(&input).is_ok());
        }
        let (send, receive) = mpsc::channel();
        if let Some(mut stdout) = child.stdout.take() {
            let limit = u64::try_from(request.max_stdout)
                .unwrap_or(u64::MAX)
                .saturating_add(1);
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                let read = stdout.by_ref().take(limit).read_to_end(&mut bytes);
                // Drain the rest so the program can finish.
                let drained = std::io::copy(&mut stdout, &mut std::io::sink());
                send.send(read.and(drained).map(|_| bytes)).is_ok()
            });
        }
        let collected = receive.recv_timeout(deadline);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) if started.elapsed() < deadline => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Ok(None) => break Err(RunError::Timeout),
                Err(_) => break Err(RunError::Io),
            }
        };
        let status = match status {
            Ok(status) => status,
            Err(error) => {
                // Best effort: the run has already failed.
                let _stopped = child.kill().and_then(|()| child.wait()).is_ok();
                return Err(error);
            }
        };
        let stdout = collected
            .map_err(|_| RunError::Timeout)?
            .map_err(|_| RunError::Io)?;
        if stdout.len() > request.max_stdout {
            return Err(RunError::OutputTooLarge);
        }
        Ok(ProcessOutput {
            status: status.code(),
            stdout,
        })
    }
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
