//! Linux x86-64 contract test for the production precise-entry trampoline.
//!
//! The probe uses the real `anchor_trampoline!` macro but does not collect. Its
//! three-argument signature makes the register-snapshot contract observable
//! without reading an untrusted pointer: the old one-argument trampoline sees
//! zero in RSI/RDX and returns before dereferencing anything. The caller is
//! naked assembly so the nonvolatile sentinels are not compiler-spilled into a
//! caller frame that could hide a broken entry snapshot.

use super::anchor_trampoline;

const SNAPSHOT_WORDS: usize = 6;
const SNAPSHOT_BYTES: usize = SNAPSHOT_WORDS * core::mem::size_of::<usize>();

const RBX_SENTINEL: usize = 0x1122_3344_5566_7788;
const R12_SENTINEL: usize = 0x2233_4455_6677_8899;
const R13_SENTINEL: usize = 0x3344_5566_7788_99aa;
const R14_SENTINEL: usize = 0x4455_6677_8899_aabb;
const R15_SENTINEL: usize = 0x5566_7788_99aa_bbcc;

#[inline(never)]
unsafe extern "C" fn snapshot_probe(anchor: usize, snapshot: *const usize, count: usize) -> usize {
    // The old macro passes only `anchor`; the caller deliberately cleared RSI
    // and RDX. Refuse before touching `snapshot` unless every transport guard
    // proves the complete six-word buffer is present immediately below anchor.
    if count != SNAPSHOT_WORDS
        || anchor <= SNAPSHOT_BYTES
        || anchor & 0xf != 0
        || snapshot as usize != anchor - SNAPSHOT_BYTES
        || ((snapshot as usize) & (core::mem::align_of::<usize>() - 1)) != 0
    {
        return 0;
    }

    // SAFETY: the naked production trampoline reserved exactly this aligned
    // stack region and passed its address only after the guards above succeed.
    let incoming = unsafe { core::slice::from_raw_parts(snapshot, count) };
    // SAFETY: `anchor` is the saved-RBP word of that same trampoline frame
    // record, which the trampoline itself just constructed.
    let incoming_rbp = unsafe { *(anchor as *const usize) };

    if incoming[0] == RBX_SENTINEL
        && incoming[1] == incoming_rbp
        && incoming[2] == R12_SENTINEL
        && incoming[3] == R13_SENTINEL
        && incoming[4] == R14_SENTINEL
        && incoming[5] == R15_SENTINEL
    {
        1
    } else {
        0
    }
}

#[unsafe(naked)]
unsafe extern "C" fn snapshot_probe_entry() -> usize {
    anchor_trampoline!(snapshot_probe_entry, snapshot_probe)
}

/// Set all SysV nonvolatile integer registers, clear the two new argument
/// registers, and call the production macro-backed entry. The old trampoline
/// deterministically returns probe value zero; the snapshot trampoline must
/// return one and preserve every value. CFI remains frame-pointer based while
/// the test wrapper reserves its own aligned call area.
#[unsafe(naked)]
unsafe extern "C" fn invoke_snapshot_probe() -> usize {
    core::arch::naked_asm!(
        ".cfi_startproc",
        "push rbp",
        ".cfi_def_cfa_offset 16",
        ".cfi_offset rbp, -16",
        "mov rbp, rsp",
        ".cfi_def_cfa_register rbp",
        "push rbx",
        ".cfi_offset rbx, -24",
        "push r12",
        ".cfi_offset r12, -32",
        "push r13",
        ".cfi_offset r13, -40",
        "push r14",
        ".cfi_offset r14, -48",
        "push r15",
        ".cfi_offset r15, -56",
        // Entry RSP is 8 mod 16; these pushes leave it 8 mod 16, so reserve
        // one word to restore the SysV 16-byte alignment before CALL.
        "sub rsp, 8",
        "mov qword ptr [rsp], rbp",
        "mov rbx, 0x1122334455667788",
        "mov r12, 0x2233445566778899",
        "mov r13, 0x33445566778899aa",
        "mov r14, 0x445566778899aabb",
        "mov r15, 0x5566778899aabbcc",
        "xor esi, esi",
        "xor edx, edx",
        // Initialize the exact future snapshot address from the caller side.
        // This makes even a malformed partial implementation safe to probe;
        // the old macro never reads it because RSI/RDX stay zero.
        "mov qword ptr [rsp - 64], 0",
        "mov qword ptr [rsp - 56], 0",
        "mov qword ptr [rsp - 48], 0",
        "mov qword ptr [rsp - 40], 0",
        "mov qword ptr [rsp - 32], 0",
        "mov qword ptr [rsp - 24], 0",
        "call {entry}",
        // RAX carries the probe's result. Check the caller-visible nonvolatile
        // state without replacing that result on success.
        "cmp rbp, qword ptr [rsp]",
        "jne 2f",
        "mov r11, 0x1122334455667788",
        "cmp rbx, r11",
        "jne 2f",
        "mov r11, 0x2233445566778899",
        "cmp r12, r11",
        "jne 2f",
        "mov r11, 0x33445566778899aa",
        "cmp r13, r11",
        "jne 2f",
        "mov r11, 0x445566778899aabb",
        "cmp r14, r11",
        "jne 2f",
        "mov r11, 0x5566778899aabbcc",
        "cmp r15, r11",
        "jne 2f",
        "jmp 3f",
        "2:",
        "xor eax, eax",
        "3:",
        "add rsp, 8",
        "pop r15",
        ".cfi_restore r15",
        "pop r14",
        ".cfi_restore r14",
        "pop r13",
        ".cfi_restore r13",
        "pop r12",
        ".cfi_restore r12",
        "pop rbx",
        ".cfi_restore rbx",
        "pop rbp",
        ".cfi_def_cfa rsp, 8",
        ".cfi_restore rbp",
        "ret",
        ".cfi_endproc",
        entry = sym snapshot_probe_entry,
    )
}

#[test]
fn linux_anchor_trampoline_transports_snapshot_and_preserves_nonvolatile_registers() {
    // This is the genuine pre-fix red: the old macro only sets RDI, while RSI
    // and RDX are zero here. It returns 0 before any snapshot-pointer read.
    assert_eq!(unsafe { invoke_snapshot_probe() }, 1);
}
