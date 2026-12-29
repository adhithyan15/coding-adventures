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

use std::cell::RefCell;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use crate::bench::{self, Target};
use crate::espruino::{put_files, BOOT_FILE};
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
        let mut board = self.board.borrow_mut();
        let board = board.as_mut().expect("opened");
        let has = |word: &[u8]| bytes.windows(word.len()).any(|w| w == word);
        board.resetting |= has(b"E.reboot()") || has(b"#R\n");
        board.stdin.write_all(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        let mut board = self.board.borrow_mut();
        board.as_mut().expect("opened").stdin.flush()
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
    for workload in workloads_run {
        for variant in ["source", "ram", "flash"] {
            let file = format!("{workload}.js");
            let source = fs::read(workloads.join(&file)).unwrap();
            let boot = fs::read(cases.join(format!("{variant}-{workload}.boot.js"))).unwrap();
            let mut link = ports.open("", target.line).unwrap();
            let attempts = put_files(
                &mut *link,
                &clock,
                &[(&file, &source), (BOOT_FILE, &boot)],
                Duration::from_secs(10),
            )
            .unwrap_or_else(|e| panic!("{variant} {workload}: upload: {e}"));
            println!("{variant} {workload}: uploaded in {attempts} attempt(s)");
            drop(link);
            let mode = format!("espruino_{variant}");
            let log = bench::collect(&ports, &clock, &target, "", &mode, workload, 2)
                .unwrap_or_else(|e| panic!("{variant} {workload}: collect: {e}"));
            fs::write(cases.join(format!("{mode}-{workload}.txt")), log).unwrap();
        }
    }
}
