//! # Raspberry Pi Pico port of the BVM20 bench
//!
//! This is the Pico's board shell: it implements the port layer
//! (`core/bench_port.h`) in Rust and runs the shared C bench core, which in
//! turn calls the Board VM library (live and embedded builds) or the workload
//! C function (native and hand-written builds).
//!
//! * Cycle counter: SysTick at the 125 MHz CPU clock. SysTick is only 24 bits
//!   wide, so its wrap interrupt counts the upper 8 bits and [`port_cycles`]
//!   joins the two halves into one free-running 32-bit counter, like the
//!   ESP32's CCOUNT and the Cortex-M4's DWT CYCCNT on the other boards.
//! * Pins: direct SIO and pad register writes, as the Pico SDK does.
//! * Serial: USB CDC. Opening the port at 1200 baud and dropping DTR resets
//!   the Pico into its USB bootloader (the Arduino convention), and so does
//!   the bench's `#B` command, so the host can reflash it without hands.

#![no_std]
#![no_main]

use core::ptr::{addr_of, addr_of_mut};

mod flash;

// Link the Board VM half (its #[no_mangle] functions and panic handler).
#[cfg(any(feature = "live", feature = "embedded"))]
use board_vm_bench_firmware as _;
use cortex_m::peripheral::syst::SystClkSource;
use cortex_m_rt::{entry, exception};
use rp2040_hal::{self as hal, pac, Clock};
use usb_device::{class_prelude::UsbBusAllocator, prelude::*};
use usbd_serial::SerialPort;

/// The second-stage boot loader, which decides how the flash is read for as
/// long as the image runs.
///
/// The Pico's flash is a Winbond W25Q-series quad chip, and this is the
/// stage pico-sdk picks for the board: quad reads at `clk_sys` / 2, 62.5 MHz
/// at 125 MHz. The generic stage used before (`03h`, one data line) is also
/// built at `clk_sys` / 2 by `rp2040-boot2`, and `03h` is only specified up
/// to 50 MHz on this chip: it ran out of specification (issue #24200).
/// A change here must be read back from the board (the boot line's
/// `flash_hz=` and `flash_mode=`), and build.sh refuses another choice.
#[link_section = ".boot2"]
#[used]
pub static BOOT2: [u8; 256] = rp2040_boot2::BOOT_LOADER_W25Q080;

const XTAL_HZ: u32 = 12_000_000;
const SIO_FUNCSEL: u8 = 5;

extern "C" {
    fn bench_core_setup();
    fn bench_core_loop();
}

// ----- State shared between main and the port functions ---------------------
//
// Single-threaded: only the SysTick handler runs concurrently, and it touches
// only SYSTICK_WRAPS.

static mut SYSTICK_WRAPS: u32 = 0;
static mut CPU_HZ: u32 = 0;
static mut TIMER: Option<hal::Timer> = None;
static mut USB_BUS: Option<UsbBusAllocator<hal::usb::UsbBus>> = None;
static mut USB: Option<(
    UsbDevice<'static, hal::usb::UsbBus>,
    SerialPort<'static, hal::usb::UsbBus>,
)> = None;

const RX_CAP: usize = 4096;
static mut RX: [u8; RX_CAP] = [0; RX_CAP];
static mut RX_HEAD: usize = 0;
static mut RX_TAIL: usize = 0;

#[exception]
fn SysTick() {
    unsafe { *addr_of_mut!(SYSTICK_WRAPS) = SYSTICK_WRAPS.wrapping_add(1) };
}

fn micros() -> u64 {
    unsafe { (*addr_of!(TIMER)).as_ref().unwrap().get_counter().ticks() }
}

/// Service USB and move received bytes into the ring buffer.
fn usb_poll() {
    let Some((dev, serial)) = (unsafe { (*addr_of_mut!(USB)).as_mut() }) else {
        return;
    };
    if dev.poll(&mut [serial]) {
        let mut buf = [0u8; 64];
        if let Ok(n) = serial.read(&mut buf) {
            for &b in &buf[..n] {
                unsafe {
                    let next = (RX_HEAD + 1) % RX_CAP;
                    if next != RX_TAIL {
                        (*addr_of_mut!(RX))[RX_HEAD] = b;
                        RX_HEAD = next;
                    }
                }
            }
        }
    }
    // 1200-baud touch: the host asks for the bootloader.
    if serial.line_coding().data_rate() == 1200 && !serial.dtr() {
        port_bootloader();
    }
}

// ----- BVM27 W0: main-stack painting ------------------------------------------
//
// cortex-m-rt puts the main stack at the top of RAM, growing down towards the
// end of the static data (`__sheap`). At boot every word between the two that
// is below the current frame gets a pattern; the lowest word that no longer
// holds it marks the deepest the stack has ever reached (interrupts included,
// since they use this stack).
//
//   __sheap                                             _stack_start
//   | painted ......................... | used since boot |
#[cfg(feature = "w0")]
mod stack {
    const PAINT: u32 = 0xA5A5_A5A5;

    extern "C" {
        static mut __sheap: u32;
        static mut _stack_start: u32;
    }

    pub fn paint() {
        let mut word = &raw mut __sheap;
        let below_frame = (cortex_m::register::msp::read() - 64) as *mut u32;
        while word < below_frame {
            // SAFETY: between the statics and this frame nothing is live.
            unsafe {
                word.write_volatile(PAINT);
                word = word.add(1);
            }
        }
    }

    /// Bytes of main stack ever used, and the bytes it could have used.
    pub fn used_and_size() -> (u32, u32) {
        let top = &raw mut _stack_start as u32;
        let floor = &raw mut __sheap as u32;
        let mut word = &raw mut __sheap;
        // SAFETY: every address read is inside the stack region.
        unsafe {
            while (word as u32) < top && word.read_volatile() == PAINT {
                word = word.add(1);
            }
        }
        (top - word as u32, top - floor)
    }
}

// ----- The port layer (core/bench_port.h) ------------------------------------

#[no_mangle]
pub extern "C" fn port_cycles() -> u32 {
    loop {
        let high = unsafe { core::ptr::read_volatile(addr_of!(SYSTICK_WRAPS)) };
        let current = cortex_m::peripheral::SYST::get_current();
        let again = unsafe { core::ptr::read_volatile(addr_of!(SYSTICK_WRAPS)) };
        if high == again {
            // SysTick counts down from 0xFF_FFFF.
            return (high << 24) | (0x00FF_FFFF - current);
        }
    }
}

#[no_mangle]
pub extern "C" fn port_cpu_hz() -> u32 {
    unsafe { CPU_HZ }
}

/// The core running this code, from SIO's CPUID (0 or 1).
#[no_mangle]
pub extern "C" fn port_core() -> u32 {
    // SAFETY: a read of a register that exists on every RP2040.
    unsafe { (*pac::SIO::ptr()).cpuid().read().bits() }
}

/// The flash clock and width, read from the SSI (core/bench_port.h).
#[no_mangle]
pub extern "C" fn port_flash_hz() -> u32 {
    // SAFETY: a read of a register that exists on every RP2040.
    let baudr = unsafe { (*pac::XIP_SSI::ptr()).baudr().read().bits() };
    flash::hz(baudr, port_cpu_hz())
}

#[no_mangle]
pub extern "C" fn port_flash_mode() -> *const u8 {
    // SAFETY: as above.
    let ctrlr0 = unsafe { (*pac::XIP_SSI::ptr()).ctrlr0().read().bits() };
    flash::mode(ctrlr0).as_ptr()
}

#[no_mangle]
pub extern "C" fn port_pin_mode(pin: u8, mode: u8) -> i32 {
    if mode > 3 {
        return -1;
    }
    let n = pin as usize;
    let mask = 1u32 << pin;
    unsafe {
        let pads = &*pac::PADS_BANK0::ptr();
        let io = &*pac::IO_BANK0::ptr();
        let sio = &*pac::SIO::ptr();
        pads.gpio(n).write(|w| {
            w.ie().set_bit();
            w.od().clear_bit();
            w.pue().bit(mode == 2);
            w.pde().bit(mode == 3)
        });
        io.gpio(n)
            .gpio_ctrl()
            .write(|w| w.funcsel().bits(SIO_FUNCSEL));
        if mode == 1 {
            sio.gpio_oe_set().write(|w| w.bits(mask));
        } else {
            sio.gpio_oe_clr().write(|w| w.bits(mask));
        }
    }
    0
}

#[no_mangle]
pub extern "C" fn port_pin_write(pin: u8, level: u8) {
    let sio = unsafe { &*pac::SIO::ptr() };
    if level != 0 {
        sio.gpio_out_set().write(|w| unsafe { w.bits(1 << pin) });
    } else {
        sio.gpio_out_clr().write(|w| unsafe { w.bits(1 << pin) });
    }
}

#[no_mangle]
pub extern "C" fn port_pin_read(pin: u8) -> i32 {
    let sio = unsafe { &*pac::SIO::ptr() };
    ((sio.gpio_in().read().bits() >> pin) & 1) as i32
}

#[no_mangle]
pub extern "C" fn port_delay_ms(ms: u16) {
    let end = micros() + ms as u64 * 1000;
    while micros() < end {}
}

#[no_mangle]
pub extern "C" fn port_millis() -> u32 {
    (micros() / 1000) as u32
}

#[no_mangle]
pub extern "C" fn port_serial_read() -> i32 {
    usb_poll();
    unsafe {
        if RX_TAIL == RX_HEAD {
            return -1;
        }
        let b = (*addr_of!(RX))[RX_TAIL];
        RX_TAIL = (RX_TAIL + 1) % RX_CAP;
        b as i32
    }
}

/// # Safety
///
/// Called from the C core: `bytes` must point to `len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn port_serial_write(bytes: *const u8, len: usize) {
    let mut rest = core::slice::from_raw_parts(bytes, len);
    let mut last_progress = micros();
    while !rest.is_empty() {
        usb_poll();
        let Some((_, serial)) = (*addr_of_mut!(USB)).as_mut() else {
            return;
        };
        if !serial.dtr() {
            return; // nobody is listening
        }
        match serial.write(rest) {
            Ok(n) if n > 0 => {
                rest = &rest[n..];
                last_progress = micros();
            }
            _ => {
                if micros() - last_progress > 2_000_000 {
                    return; // the host stopped reading
                }
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn port_serial_flush() {
    let start = micros();
    loop {
        usb_poll();
        let Some((_, serial)) = (unsafe { (*addr_of_mut!(USB)).as_mut() }) else {
            return;
        };
        if serial.flush().is_ok() || micros() - start > 2_000_000 {
            return;
        }
    }
}

#[no_mangle]
pub extern "C" fn port_reset() {
    cortex_m::peripheral::SCB::sys_reset();
}

#[no_mangle]
pub extern "C" fn port_bootloader() {
    hal::rom_data::reset_to_usb_boot(0, 0);
    #[allow(clippy::empty_loop)]
    loop {}
}

struct Slice<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl core::fmt::Write for Slice<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for &b in s.as_bytes() {
            if self.len < self.buf.len() {
                self.buf[self.len] = b;
                self.len += 1;
            }
        }
        Ok(())
    }
}

/// # Safety
///
/// Called from the C core: `buf` must point to `cap` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn port_info(buf: *mut u8, cap: usize) -> usize {
    use core::fmt::Write;
    let chip_id = (*pac::SYSINFO::ptr()).chip_id().read().bits();
    let mut out = Slice {
        buf: core::slice::from_raw_parts_mut(buf, cap),
        len: 0,
    };
    // The four registers that decide how flash is read (BVM21a, "Flash clock
    // and read mode"): the SSI's baud divider and two read-format registers,
    // and XIP_CTRL, whose EN bit says whether the XIP cache is on. They, not
    // the second stage's bytes, are what two Pico images must agree on.
    let ssi = &*pac::XIP_SSI::ptr();
    let xip = &*pac::XIP_CTRL::ptr();
    let _ = write!(
        out,
        " ssi_baudr={} ssi_ctrlr0={} ssi_spi_ctrlr0={} xip_ctrl={}",
        ssi.baudr().read().bits(),
        ssi.ctrlr0().read().bits(),
        ssi.spi_ctrlr0().read().bits(),
        xip.ctrl().read().bits()
    );
    let _ = write!(
        out,
        " chip=RP2040 chip_id={chip_id:08x} rom_version={} sdk=rp2040-hal-0.10",
        hal::rom_data::rom_version_number()
    );
    #[cfg(feature = "w0")]
    {
        let (used, size) = stack::used_and_size();
        let _ = write!(out, " main_stack_bytes={size} main_stack_used={used}");
    }
    out.len
}

/// The Board VM library's panic handler calls this (core/bench_port.h):
/// restart the board.
#[no_mangle]
pub extern "C" fn port_panic() -> ! {
    cortex_m::peripheral::SCB::sys_reset();
}

/// Without the Board VM library (native and hand-written images) the port
/// supplies the panic handler itself: restart, as the VM's handler does.
#[cfg(not(any(feature = "live", feature = "embedded")))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    port_panic()
}

// ----- Startup ----------------------------------------------------------------

#[entry]
fn main() -> ! {
    #[cfg(feature = "w0")]
    stack::paint(); // first, while the stack is at its shallowest
    let mut pac = pac::Peripherals::take().unwrap();
    let core = pac::CorePeripherals::take().unwrap();
    let mut watchdog = hal::Watchdog::new(pac.WATCHDOG);
    let clocks = hal::clocks::init_clocks_and_plls(
        XTAL_HZ,
        pac.XOSC,
        pac.CLOCKS,
        pac.PLL_SYS,
        pac.PLL_USB,
        &mut pac.RESETS,
        &mut watchdog,
    )
    .ok()
    .unwrap();

    // Take IO_BANK0 and PADS_BANK0 out of reset; the port drives them
    // directly through the SIO and pad registers, so the typed pin handles
    // are not kept.
    let sio = hal::Sio::new(pac.SIO);
    let _ = hal::gpio::Pins::new(
        pac.IO_BANK0,
        pac.PADS_BANK0,
        sio.gpio_bank0,
        &mut pac.RESETS,
    );

    unsafe {
        CPU_HZ = clocks.system_clock.freq().to_Hz();
        TIMER = Some(hal::Timer::new(pac.TIMER, &mut pac.RESETS, &clocks));
    }

    let mut syst = core.SYST;
    syst.set_clock_source(SystClkSource::Core);
    syst.set_reload(0x00FF_FFFF);
    syst.clear_current();
    syst.enable_interrupt();
    syst.enable_counter();

    unsafe {
        USB_BUS = Some(UsbBusAllocator::new(hal::usb::UsbBus::new(
            pac.USBCTRL_REGS,
            pac.USBCTRL_DPRAM,
            clocks.usb_clock,
            true,
            &mut pac.RESETS,
        )));
        let bus = (*addr_of!(USB_BUS)).as_ref().unwrap();
        let serial = SerialPort::new(bus);
        let dev = UsbDeviceBuilder::new(bus, UsbVidPid(0x2E8A, 0x000A))
            .strings(&[StringDescriptors::default()
                .manufacturer("coding-adventures")
                .product("Board VM bench")
                .serial_number("BVM20")])
            .unwrap()
            .device_class(usbd_serial::USB_CLASS_CDC)
            .build();
        USB = Some((dev, serial));
        bench_core_setup();
    }

    loop {
        usb_poll();
        unsafe { bench_core_loop() };
    }
}
