//! Trap-CSR file tests: encodings roundtrip, WARL holds, and trap
//! entry/return move the exact bits the privileged ISA names.

use emu_cpu_rv32::{
    CsrFile, Privilege, TrapCause, CSR_MCAUSE, CSR_MEPC, CSR_MSTATUS, CSR_MTVAL, CSR_MTVEC,
    MTVEC_MODE_DIRECT, MTVEC_MODE_VECTORED,
};

#[test]
fn mpp_encodes_two_modes_and_refuses_two() {
    assert_eq!(Privilege::from_mpp(0), Some(Privilege::U));
    assert_eq!(Privilege::from_mpp(3), Some(Privilege::M));
    assert_eq!(Privilege::from_mpp(1), None);
    assert_eq!(Privilege::from_mpp(2), None);
    assert_eq!(Privilege::U.mpp_bits(), 0);
    assert_eq!(Privilege::M.mpp_bits(), 3);
}

#[test]
fn every_cause_roundtrips_through_mcause() {
    let causes = [
        TrapCause::InstrMisaligned,
        TrapCause::InstrFault,
        TrapCause::IllegalInsn,
        TrapCause::Breakpoint,
        TrapCause::LoadMisaligned,
        TrapCause::LoadFault,
        TrapCause::StoreMisaligned,
        TrapCause::StoreFault,
        TrapCause::EcallU,
        TrapCause::EcallM,
        TrapCause::MachineSoft,
        TrapCause::MachineTimer,
        TrapCause::MachineExternal,
    ];
    assert_eq!(causes.len(), 13);
    for cause in causes {
        assert_eq!(TrapCause::from_mcause(cause.mcause()), Some(cause));
        assert_eq!(cause.is_interrupt(), cause.mcause() & (1 << 31) != 0);
    }
}

#[test]
fn unknown_mcause_codes_refuse() {
    // Exception 9 and 10 are reserved; interrupt 0 is reserved.
    assert_eq!(TrapCause::from_mcause(9), None);
    assert_eq!(TrapCause::from_mcause(10), None);
    assert_eq!(TrapCause::from_mcause(1 << 31), None);
    // S-mode causes are outside slice 1.
    assert_eq!(TrapCause::from_mcause((1 << 31) | 1), None);
    assert_eq!(TrapCause::from_mcause((1 << 31) | 9), None);
}

#[test]
fn reset_reads_zero_and_unknown_csrs_refuse() {
    let file = CsrFile::reset();
    for addr in [CSR_MSTATUS, CSR_MTVEC, CSR_MEPC, CSR_MCAUSE, CSR_MTVAL] {
        assert_eq!(file.read(addr), Some(0));
    }
    assert_eq!(file.read(0x000), None);
    assert_eq!(file.read(0xFFF), None);
    assert_eq!(file.read(0x300 + 1), None);
    assert_eq!(file.write(0xFFF, 1), None);
}

#[test]
fn plain_csrs_roundtrip() {
    let file = CsrFile::reset();
    let file = file.write(CSR_MEPC, 0x1000).expect("mepc writes");
    let file = file.write(CSR_MTVAL, 0x2000).expect("mtval writes");
    assert_eq!(file.read(CSR_MEPC), Some(0x1000));
    assert_eq!(file.read(CSR_MTVAL), Some(0x2000));
}

#[test]
fn reserved_mpp_writes_hold_the_field() {
    // MPP = 01/10 are reserved: a write holding them keeps the old
    // value while the other bits land (WARL).
    let file = CsrFile::reset();
    let m_mode = file
        .write(CSR_MSTATUS, 3 << 11 | 8)
        .expect("mstatus writes");
    assert_eq!(m_mode.read(CSR_MSTATUS), Some(3 << 11 | 8));
    let held = m_mode
        .write(CSR_MSTATUS, 0b01 << 11)
        .expect("reserved mpp writes");
    assert_eq!(held.read(CSR_MSTATUS), Some(3 << 11));
    let held2 = m_mode
        .write(CSR_MSTATUS, 2 << 11 | 8)
        .expect("reserved mpp writes");
    assert_eq!(held2.read(CSR_MSTATUS), Some(3 << 11 | 8));
}

#[test]
fn reserved_mtvec_mode_writes_hold_the_field() {
    let file = CsrFile::reset();
    let direct = file
        .write(CSR_MTVEC, 0x100 | MTVEC_MODE_DIRECT)
        .expect("mtvec writes");
    assert_eq!(direct.trap_base(), 0x100);
    let held = direct
        .write(CSR_MTVEC, 0x200 | 2)
        .expect("reserved mode writes");
    assert_eq!(held.read(CSR_MTVEC), Some(0x200 | MTVEC_MODE_DIRECT));
    let vectored = file
        .write(CSR_MTVEC, 0x100 | MTVEC_MODE_VECTORED)
        .expect("mtvec writes");
    assert_eq!(vectored.read(CSR_MTVEC), Some(0x100 | MTVEC_MODE_VECTORED));
}

#[test]
fn trap_entry_from_u_sets_every_field() {
    // mtvec direct at 0x400; MIE set before the trap.
    let file = CsrFile::reset();
    let file = file.write(CSR_MTVEC, 0x400).expect("mtvec writes");
    let file = file.write(CSR_MSTATUS, 8).expect("mstatus writes");
    let (file, handler) = file.trap_entry(Privilege::U, TrapCause::EcallU, 0x1000, 0);
    assert_eq!(handler, 0x400);
    assert_eq!(file.read(CSR_MEPC), Some(0x1000));
    assert_eq!(file.read(CSR_MCAUSE), Some(8));
    // MIE saved to MPIE then cleared; MPP records U.
    let mstatus = file.read(CSR_MSTATUS).expect("mstatus reads");
    assert_eq!(mstatus & 8, 0);
    assert_eq!(mstatus & (1 << 7), 1 << 7);
    assert_eq!((mstatus >> 11) & 0b11, 0);
}

#[test]
fn trap_entry_from_m_records_m() {
    let file = CsrFile::reset();
    let file = file.write(CSR_MTVEC, 0x400).expect("mtvec writes");
    let (file, handler) = file.trap_entry(Privilege::M, TrapCause::IllegalInsn, 0x2000, 0x2000);
    assert_eq!(handler, 0x400);
    assert_eq!(file.read(CSR_MCAUSE), Some(2));
    assert_eq!(file.read(CSR_MTVAL), Some(0x2000));
    let mstatus = file.read(CSR_MSTATUS).expect("mstatus reads");
    assert_eq!((mstatus >> 11) & 0b11, 3);
}

#[test]
fn vectored_interrupt_adds_four_times_code() {
    let file = CsrFile::reset();
    let file = file
        .write(CSR_MTVEC, 0x400 | MTVEC_MODE_VECTORED)
        .expect("mtvec writes");
    // Machine timer (code 7): BASE + 28.
    let (_, handler) = file.trap_entry(Privilege::U, TrapCause::MachineTimer, 0x1000, 0);
    assert_eq!(handler, 0x400 + 28);
    // Exceptions ignore vectoring even in vectored mode.
    let (_, handler) = file.trap_entry(Privilege::U, TrapCause::EcallU, 0x1000, 0);
    assert_eq!(handler, 0x400);
}

#[test]
fn trap_return_restores_mode_and_interrupts() {
    // Trap from U with MIE set, then return.
    let file = CsrFile::reset();
    let file = file.write(CSR_MTVEC, 0x400).expect("mtvec writes");
    let file = file.write(CSR_MSTATUS, 8).expect("mstatus writes");
    let (file, _) = file.trap_entry(Privilege::U, TrapCause::EcallU, 0x1000, 0);
    let (file, mode, pc) = file.trap_return();
    assert_eq!(mode, Privilege::U);
    assert_eq!(pc, 0x1000);
    let mstatus = file.read(CSR_MSTATUS).expect("mstatus reads");
    assert_eq!(mstatus & 8, 8);
    assert_eq!(mstatus & (1 << 7), 1 << 7);
    assert_eq!((mstatus >> 11) & 0b11, 0);
}

#[test]
fn trap_return_to_m_keeps_m_until_reset() {
    let file = CsrFile::reset();
    let (file, _) = file.trap_entry(Privilege::M, TrapCause::EcallM, 0x3000, 0);
    let (file, mode, pc) = file.trap_return();
    assert_eq!(mode, Privilege::M);
    assert_eq!(pc, 0x3000);
    // MPP reset to U for the next trap even though we returned to M.
    let mstatus = file.read(CSR_MSTATUS).expect("mstatus reads");
    assert_eq!((mstatus >> 11) & 0b11, 0);
}

#[test]
fn trap_roundtrip_preserves_scratch() {
    // The trap transitions touch only the trap CSRs: scratch rides along.
    let file = CsrFile::reset();
    let file = file.write(0x340, 0xDEAD).expect("mscratch writes");
    let (file, _) = file.trap_entry(Privilege::U, TrapCause::Breakpoint, 0x500, 0x500);
    let (file, _, _) = file.trap_return();
    assert_eq!(file.read(0x340), Some(0xDEAD));
}
