//! Regression test for the instruction-cache hazard (#22843).
//!
//! Install a function, run it (so the CPU has really fetched it), overwrite
//! the **same bytes** with a different function and run it again.  With a
//! correct installer the second answer is the new one.  Without the flush,
//! AArch64 is allowed to answer with the old one.
//!
//! A passing run cannot prove the flush is there, because stale fetches are
//! not guaranteed to happen.  A failing run does prove something is wrong.
//!
//! Off Apple Silicon there is no installer to test, so the test is reported
//! as **ignored** with the reason rather than passing while doing nothing.

#[test]
#[cfg_attr(
    not(all(target_os = "macos", target_arch = "aarch64")),
    ignore = "needs an Apple Silicon (aarch64 macOS) host: CodePage does not exist elsewhere"
)]
fn rewritten_code_is_what_runs() {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        use jit_loader_macos::{CodePage, LoaderError};

        /// ARM64 for `fn() -> u64 { n }`: `movz x0, #n` then `ret`.
        fn returns(n: u16) -> [u8; 8] {
            let movz = 0xD280_0000_u32 | (u32::from(n) << 5);
            let mut code = [0u8; 8];
            code[..4].copy_from_slice(&movz.to_le_bytes());
            code[4..].copy_from_slice(&0xD65F_03C0_u32.to_le_bytes());
            code
        }

        let mut page = CodePage::new(&returns(0)).expect("install");
        // SAFETY: every version written below has the signature `fn() -> u64`.
        let f: extern "C" fn() -> u64 = unsafe { page.as_function() };
        assert_eq!(f(), 0);

        // Many rounds: a stale fetch is a matter of chance.
        for n in 1..=1000_u16 {
            // SAFETY: only this thread has the page, and it is not inside it.
            unsafe { page.rewrite(&returns(n)) }.expect("rewrite");
            assert_eq!(f(), u64::from(n));
        }

        // Refused input leaves the installed code alone.
        // SAFETY: as above.
        unsafe {
            assert!(matches!(page.rewrite(&[]), Err(LoaderError::EmptyCode)));
            let too_big = vec![0u8; page.len() + 1];
            assert!(matches!(page.rewrite(&too_big), Err(LoaderError::DoesNotFit { .. })));
        }
        assert_eq!(f(), 1000);
    }

    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    panic!("this test only means something on an Apple Silicon host");
}
