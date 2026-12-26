//! The fake passes the port's conformance checks, and a port that breaks one
//! rule does not.

use credential_store::fake::FakeFlash;
use credential_store::{conformance, FlashError, FlashGeometry, FlashRegion};
use mono_clock::{Ticks, Wait};

#[test]
fn the_fake_conforms() {
    for (program_bytes, erased) in [(1, 0xFF), (4, 0xFF), (8, 0x00)] {
        let mut flash = FakeFlash::new(FlashGeometry {
            blocks: 3,
            block_bytes: 256,
            program_bytes,
            programs_per_unit: 1,
            erased,
            endurance: 1,
        });
        assert_eq!(conformance::check(&mut flash, Ticks(0)), Ok(()));
    }
}

/// Negative control: an adapter that calls unreadable or dirty cells blank.
struct AlwaysBlank(FakeFlash);

impl FlashRegion for AlwaysBlank {
    fn geometry(&self) -> FlashGeometry {
        self.0.geometry()
    }
    fn read(&mut self, o: u32, b: &mut [u8], w: Wait) -> Result<(), FlashError> {
        self.0.read(o, b, w)
    }
    fn blank_check(&mut self, o: u32, l: u32, w: Wait) -> Result<bool, FlashError> {
        self.0.blank_check(o, l, w).map(|_| true)
    }
    fn program(&mut self, o: u32, d: &[u8], w: Wait) -> Result<(), FlashError> {
        self.0.program(o, d, w)
    }
    fn erase(&mut self, b: u16, w: Wait) -> Result<(), FlashError> {
        self.0.erase(b, w)
    }
    fn sync(&mut self, w: Wait) -> Result<(), FlashError> {
        self.0.sync(w)
    }
}

#[test]
fn a_lying_blank_check_is_found() {
    let mut flash = AlwaysBlank(FakeFlash::small(3));
    assert_eq!(
        conformance::check(&mut flash, Ticks(0)),
        Err("blank after program")
    );
}

/// A port that breaks one rule, to show the checks look at that rule.
#[derive(Clone, Copy, Debug)]
enum Flaw {
    Geometry(FlashGeometry),
    EraseFails,
    SyncFails,
    BlankNever,
    ProgramFails,
    ReadsWrong,
    ReadsBeyond,
    AcceptsUnaligned,
    IgnoresDeadline,
}

struct Flawed(FakeFlash, Flaw);

impl FlashRegion for Flawed {
    fn geometry(&self) -> FlashGeometry {
        match self.1 {
            Flaw::Geometry(g) => g,
            _ => self.0.geometry(),
        }
    }
    fn read(&mut self, o: u32, b: &mut [u8], w: Wait) -> Result<(), FlashError> {
        let got = self.0.read(o, b, w);
        match self.1 {
            Flaw::ReadsWrong => got.map(|()| b.fill(0)),
            Flaw::ReadsBeyond if got == Err(FlashError::OutOfRange) => Ok(()),
            _ => got,
        }
    }
    fn blank_check(&mut self, o: u32, l: u32, w: Wait) -> Result<bool, FlashError> {
        match self.1 {
            Flaw::BlankNever => Ok(false),
            _ => self.0.blank_check(o, l, w),
        }
    }
    fn program(&mut self, o: u32, d: &[u8], w: Wait) -> Result<(), FlashError> {
        match (self.1, self.0.program(o, d, w)) {
            (Flaw::ProgramFails, _) => Err(FlashError::Hardware),
            (Flaw::AcceptsUnaligned, Err(FlashError::Unaligned)) => Ok(()),
            (_, got) => got,
        }
    }
    fn erase(&mut self, b: u16, w: Wait) -> Result<(), FlashError> {
        match self.1 {
            Flaw::EraseFails => Err(FlashError::Hardware),
            Flaw::IgnoresDeadline => self.0.erase(b, Wait::NoWait),
            _ => self.0.erase(b, w),
        }
    }
    fn sync(&mut self, w: Wait) -> Result<(), FlashError> {
        match self.1 {
            Flaw::SyncFails => Err(FlashError::Hardware),
            _ => self.0.sync(w),
        }
    }
}

#[test]
fn each_check_finds_its_flaw() {
    let good = FakeFlash::small(3).geometry();
    for (flaw, found) in [
        (
            Flaw::Geometry(FlashGeometry {
                program_bytes: 0,
                ..good
            }),
            "geometry",
        ),
        (
            Flaw::Geometry(FlashGeometry {
                program_bytes: 512,
                ..good
            }),
            "geometry",
        ),
        (
            Flaw::Geometry(FlashGeometry { blocks: 1, ..good }),
            "geometry",
        ),
        (
            Flaw::Geometry(FlashGeometry { erased: 7, ..good }),
            "geometry",
        ),
        (Flaw::EraseFails, "erase"),
        (Flaw::SyncFails, "sync"),
        (Flaw::BlankNever, "blank after erase"),
        (Flaw::ProgramFails, "program"),
        (Flaw::ReadsWrong, "read back"),
        (Flaw::ReadsBeyond, "read past end"),
        (Flaw::AcceptsUnaligned, "unaligned offset"),
        (Flaw::IgnoresDeadline, "expired wait"),
    ] {
        let mut flash = Flawed(FakeFlash::small(3), flaw);
        assert_eq!(
            conformance::check(&mut flash, Ticks(0)),
            Err(found),
            "{flaw:?}"
        );
    }
}
