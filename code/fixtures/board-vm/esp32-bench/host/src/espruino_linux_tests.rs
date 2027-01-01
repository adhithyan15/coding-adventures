//! The host tool's Espruino code against the real interpreter: Espruino's
//! Linux build with the bvmbench library. Ignored by default, because it
//! needs that binary; run it with
//! `interp/espruino/test_espruino_linux.py <binary>`, which generates the
//! boot code and checks the logs this writes against the oracle.
//!
//! The "serial port" is the process's stdin and stdout. The board resetting
//! (`#R`, `E.reboot()`) ends the process, and the next open starts it again
//! in the same directory, where its Storage file persists, as flash does.
//! The process takes a moment to exit, so the port remembers that a reset was
//! sent and the next open waits for it: otherwise it could write to a board
//! that is on its way down ("Broken pipe", seen on a busy machine).
//!
//! The process can also end unasked. Linux Espruino calls `exit(0)` on a
//! second Ctrl-C on an empty line within 5 s (src/jsinteractive.c,
//! `jsiLoop`; a board has no such rule), and the host tool's prompt sync
//! sends Ctrl-C again every 500 ms until the board answers, so one slow
//! round ends the process. A dead process is treated as a board that reset:
//! the next write starts it again and is itself lost, as bytes sent to a
//! booting board are, and the host tool's retries carry on from there.
//!
//! It also crashes, now and then, during an upload: a stack overflow in
//! Espruino's own `jsiIdle`, where `jshPopIOEvent` copies an input event into
//! a 64-byte array by a length from the input buffer, which the input thread
//! writes with no lock (AddressSanitizer shows the overflow and
//! ThreadSanitizer the race; `assert` is compiled out of this build, so the
//! stack check aborts it). `put_files`
//! allows three attempts, which two crashes and a Ctrl-C exit use up, so the
//! test uploads again, a few times at most, if and only if the process
//! crashed during that upload. An upload is checked by CRC and every trial
//! by the oracle, so a crash cannot pass as a result. What each cell cost is
//! written to uploads.txt, which test_espruino_linux.py adds up, and one
//! test here sends the signal itself, so that the re-upload is exercised on
//! every run and not only when Espruino happens to crash.

use std::cell::{Cell, RefCell};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use crate::bench::{self, Target};
use crate::espruino::{put_files, Upload, BOOT_FILE};
use crate::link::{ByteLink, LineSettings, SerialPorts};
use crate::os::SystemClock;

struct Board {
    child: Child,
    stdin: ChildStdin,
    out: Receiver<Vec<u8>>,
    /// A reset command has been written since the process started.
    resetting: bool,
}

impl Drop for Board {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start(binary: &Path, dir: &Path) -> io::Result<Board> {
    let mut child = Command::new(binary)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let stdin = child.stdin.take().expect("piped");
    let mut stdout = child.stdout.take().expect("piped");
    let (send, out) = channel();
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = stdout.read(&mut buf) {
            if send.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    Ok(Board {
        child,
        stdin,
        out,
        resetting: false,
    })
}

#[derive(Clone)]
struct Process {
    binary: PathBuf,
    dir: PathBuf,
    board: Rc<RefCell<Option<Board>>>,
    /// How many times the process was found ended and started again.
    resets: Rc<Cell<u32>>,
    /// How many of those were because a signal killed it.
    crashes: Rc<Cell<u32>>,
}

impl SerialPorts for Process {
    fn open(&self, _: &str, _: LineSettings) -> io::Result<Box<dyn ByteLink>> {
        let mut board = self.board.borrow_mut();
        let running = match board.as_mut() {
            Some(b) => {
                // A board told to reset is given time to exit; one that does
                // not is killed and replaced when `b` is dropped below.
                let deadline = Instant::now() + Duration::from_secs(10);
                while b.resetting && b.child.try_wait()?.is_none() && Instant::now() < deadline {
                    thread::sleep(Duration::from_millis(5));
                }
                !b.resetting && b.child.try_wait()?.is_none()
            }
            None => false,
        };
        if !running {
            *board = Some(start(&self.binary, &self.dir)?);
        }
        Ok(Box::new(self.clone()))
    }
    fn find_usb(&self, _: u16, _: u16) -> Option<String> {
        None
    }
}

impl ByteLink for Process {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut board = self.board.borrow_mut();
        let board = board.as_mut().expect("opened");
        // Whole messages fit: the reader sends at most 4 KiB at a time.
        match board.out.recv_timeout(Duration::from_millis(5)) {
            Ok(bytes) => {
                assert!(bytes.len() <= buf.len(), "read buffer under 4 KiB");
                buf[..bytes.len()].copy_from_slice(&bytes);
                Ok(bytes.len())
            }
            Err(_) => Ok(0),
        }
    }
    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut slot = self.board.borrow_mut();
        let board = slot.as_mut().expect("opened");
        let has = |word: &[u8]| bytes.windows(word.len()).any(|w| w == word);
        board.resetting |= has(b"E.reboot()") || has(b"#R\n");
        let exited = board.child.try_wait()?;
        if exited.is_none() {
            match board.stdin.write_all(bytes) {
                Err(e) if e.kind() == io::ErrorKind::BrokenPipe => {}
                written => return written,
            }
        }
        if exited.is_some_and(|status| status.code().is_none()) {
            self.crashes.set(self.crashes.get() + 1);
        }
        self.resets.set(self.resets.get() + 1);
        // Visible with --nocapture: a restart is never silent.
        println!("espruino: the process had ended ({exited:?}); restarted, write lost");
        *slot = Some(start(&self.binary, &self.dir)?);
        Ok(())
    }
    fn flush(&mut self) -> io::Result<()> {
        let mut board = self.board.borrow_mut();
        match board.as_mut().expect("opened").stdin.flush() {
            // The process ended; the next write restarts it.
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
            flushed => flushed,
        }
    }
}

/// `read` needs room for what the reader thread sends.
struct Buffered(Box<dyn ByteLink>, Vec<u8>);

impl ByteLink for Buffered {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.1.is_empty() {
            let mut all = [0u8; 4096];
            let n = self.0.read(&mut all)?;
            self.1.extend_from_slice(&all[..n]);
        }
        let n = buf.len().min(self.1.len());
        buf[..n].copy_from_slice(&self.1[..n]);
        self.1.drain(..n);
        Ok(n)
    }
    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.write_all(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

struct Ports(Process);

impl SerialPorts for Ports {
    fn open(&self, path: &str, settings: LineSettings) -> io::Result<Box<dyn ByteLink>> {
        Ok(Box::new(Buffered(self.0.open(path, settings)?, Vec::new())))
    }
    fn find_usb(&self, vid: u16, pid: u16) -> Option<String> {
        self.0.find_usb(vid, pid)
    }
}

/// `put_files`, again if the process crashed during it: at most four
/// uploads. Returns how many it took and what the last one cost. Any other
/// failure, or a crash on every upload, is the error.
fn upload_again_if_crashed(
    link: &mut dyn ByteLink,
    clock: &SystemClock,
    files: &[(&str, &[u8])],
    crashes: &Cell<u32>,
) -> io::Result<(u32, Upload)> {
    let mut uploads = 0;
    loop {
        let crashed = crashes.get();
        uploads += 1;
        match put_files(link, clock, files, Duration::from_secs(10)) {
            Ok(sent) => return Ok((uploads, sent)),
            Err(e) if uploads < 4 && crashes.get() > crashed => {
                println!("crashed, uploading again: {e}");
            }
            Err(e) => return Err(e),
        }
    }
}

/// A port that sends the process SIGABRT, as its own stack check would, just
/// before the first `left` statements that write a file.
struct Aborting {
    link: Box<dyn ByteLink>,
    process: Process,
    left: u32,
}

impl ByteLink for Aborting {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.link.read(buf)
    }
    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        let writes: &[u8] = b"require('Storage').write(";
        if self.left > 0 && bytes.windows(writes.len()).any(|w| w == writes) {
            self.left -= 1;
            let mut board = self.process.board.borrow_mut();
            let child = &mut board.as_mut().expect("opened").child;
            let killed = Command::new("/bin/kill")
                .args(["-ABRT", &child.id().to_string()])
                .status()?;
            assert!(killed.success(), "kill failed");
            let deadline = Instant::now() + Duration::from_secs(10);
            while child.try_wait()?.is_none() {
                assert!(Instant::now() < deadline, "SIGABRT did not end it");
                thread::sleep(Duration::from_millis(5));
            }
        }
        self.link.write_all(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.link.flush()
    }
}

/// The re-upload, forced: a crash in each of `put_files`' three attempts.
#[test]
#[ignore = "needs Espruino's Linux build; see test_espruino_linux.py"]
fn real_espruino_uploads_again_after_crashes() {
    let var =
        |name: &str| PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("set {name}")));
    let dir = var("BVM_ESPRUINO_CASES").join("abort");
    fs::create_dir_all(&dir).unwrap();
    let process = Process {
        binary: var("BVM_ESPRUINO_LINUX"),
        dir,
        board: Rc::default(),
        resets: Rc::default(),
        crashes: Rc::default(),
    };
    let line = LineSettings {
        baud: 115_200,
        dtr: false,
        rts: false,
    };
    let mut link = Aborting {
        link: Ports(process.clone()).open("", line).unwrap(),
        process: process.clone(),
        left: 3,
    };
    let (uploads, _) = upload_again_if_crashed(
        &mut link,
        &SystemClock::new(),
        &[("x.js", b"var x;"), (BOOT_FILE, b"print(1)")],
        &process.crashes,
    )
    .expect("an upload once the crashes stop");
    assert!(uploads >= 2, "the first upload survived three crashes");
    assert!(process.crashes.get() >= 3, "not every signal was seen");
    println!("forced crashes: uploaded on upload {uploads}");
}

/// The restart, forced: two Ctrl-C on an empty line end the process, and an
/// upload through the same port must still succeed. Without this, a run that
/// happened never to hit the rule would say nothing about it.
#[test]
#[ignore = "needs Espruino's Linux build; see test_espruino_linux.py"]
fn real_espruino_outlives_a_second_ctrl_c() {
    let var =
        |name: &str| PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("set {name}")));
    // Its own directory: the Storage file is per directory.
    let dir = var("BVM_ESPRUINO_CASES").join("ctrl-c");
    fs::create_dir_all(&dir).unwrap();
    let process = Process {
        binary: var("BVM_ESPRUINO_LINUX"),
        dir,
        board: Rc::default(),
        resets: Rc::default(),
        crashes: Rc::default(),
    };
    let ports = Ports(process.clone());
    let clock = SystemClock::new();
    let line = LineSettings {
        baud: 115_200,
        dtr: false,
        rts: false,
    };
    let mut link = ports.open("", line).unwrap();
    let exited = || {
        let mut board = process.board.borrow_mut();
        board.as_mut().expect("opened").child.try_wait().unwrap()
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while exited().is_none() && Instant::now() < deadline {
        link.write_all(&[0x03]).unwrap();
        // Looked at before the next write, which would restart it.
        thread::sleep(Duration::from_millis(300));
    }
    assert!(exited().is_some(), "the second Ctrl-C did not end it");
    put_files(
        &mut *link,
        &clock,
        &[(BOOT_FILE, b"print(1)")],
        Duration::from_secs(10),
    )
    .expect("an upload to the restarted process");
}

#[test]
#[ignore = "needs Espruino's Linux build; see test_espruino_linux.py"]
fn real_espruino_runs_every_cell_through_the_host_tool() {
    let var =
        |name: &str| PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("set {name}")));
    let binary = var("BVM_ESPRUINO_LINUX");
    let cases = var("BVM_ESPRUINO_CASES");
    let workloads = var("BVM_ESPRUINO_WORKLOADS");
    let ports = Ports(Process {
        binary,
        dir: cases.clone(),
        board: Rc::default(),
        resets: Rc::default(),
        crashes: Rc::default(),
    });
    let clock = SystemClock::new();
    let target = Target {
        name: "esp32".into(),
        line: LineSettings {
            baud: 115_200,
            dtr: false,
            rts: false,
        },
    };
    // BVM_ESPRUINO_ONLY names one workload, for the control passes.
    let only = std::env::var("BVM_ESPRUINO_ONLY").ok();
    let workloads_run: Vec<&str> = ["toggle", "mix", "pulse"]
        .into_iter()
        .filter(|w| only.as_deref().is_none_or(|o| o == *w))
        .collect();
    assert!(
        !workloads_run.is_empty(),
        "BVM_ESPRUINO_ONLY names no workload"
    );
    let mut record = fs::File::create(cases.join("uploads.txt")).unwrap();
    for workload in workloads_run {
        for variant in ["source", "ram", "flash"] {
            let file = format!("{workload}.js");
            let source = fs::read(workloads.join(&file)).unwrap();
            let boot = fs::read(cases.join(format!("{variant}-{workload}.boot.js"))).unwrap();
            let mut link = ports.open("", target.line).unwrap();
            let before = (ports.0.resets.get(), ports.0.crashes.get());
            let (uploads, sent) = upload_again_if_crashed(
                &mut *link,
                &clock,
                &[(&file, &source), (BOOT_FILE, &boot)],
                &ports.0.crashes,
            )
            .unwrap_or_else(|e| panic!("{variant} {workload}: upload: {e}"));
            println!(
                "{variant} {workload}: uploaded in {} attempt(s)",
                sent.attempts
            );
            drop(link);
            let mode = format!("espruino_{variant}");
            let log = bench::collect(&ports, &clock, &target, "", &mode, workload, 2)
                .unwrap_or_else(|e| panic!("{variant} {workload}: collect: {e}"));
            fs::write(cases.join(format!("{mode}-{workload}.txt")), log).unwrap();
            // Counted over the upload and the collection.
            writeln!(
                record,
                "{mode}-{workload} uploads={uploads} attempts={} restarts={} \
                 resets={} crashes={}",
                sent.attempts,
                sent.restarts,
                ports.0.resets.get() - before.0,
                ports.0.crashes.get() - before.1,
            )
            .unwrap();
        }
    }
}
