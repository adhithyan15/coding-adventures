"""Builds the sources for p8_real_runtime.sh in a work directory.

This runs against a tree from before BVM22a step 3.1c only: what it generates
names `CapabilitySet` and `capabilities()`, which that step removed.

Given a copy of board-vm-ir (WORK/ir) and two copies of board-vm-runtime
(WORK/runtime-plain, WORK/runtime-guarded), this:

  1. leaves runtime-plain as it is: today's dispatch;
  2. edits runtime-guarded so that every arm of `call` and `call_extended`,
     and every release arm of `release_all`, first tests a constant
     `H::FEATURES` for its feature (the feature comes from the registry's own
     call table, so the two cannot disagree);
  3. generates a HAL that implements all of BoardHal's methods, each calling
     an opaque `hw_<feature>` function, and four bare-metal images around it:

         image-plain-all       today's runtime
         image-guarded-all     the guarded runtime, every feature bit set
         image-plain-blink     today's runtime (it has no feature constant)
         image-guarded-blink   the guarded runtime, live_vm + gpio + time

The edits are text replacements against the runtime source of the commit
this file is checked in with. Each one asserts that it applied, so a changed
runtime makes this script fail rather than build something else.

The guard here is `if !H::FEATURES.contains(..) { return Err(..) }`, which is
the same shape as BVM22a's `let Some(witness) = .. else { return Err(..) }`:
a test of a constant of the HAL type, first thing in the arm. The witness form
itself needs the trait split and is compared in ../p8.sh.

Usage: gen.py WORK
"""
import re, os, sys
S = os.path.abspath(sys.argv[1])
for v in ("plain", "guarded"):
    p = f"{S}/runtime-{v}/Cargo.toml"
    t = open(p).read()
    if "[workspace]" not in t:
        t = t.replace('path = "../board-vm-ir"', 'path = "../ir"') + "\n[workspace]\n"
        open(p, "w").write(t)

src = open(f"{S}/runtime-plain/src/lib.rs").read()

# ---- the call-to-feature map, read from the registry itself
feat = {}
ir = open(f"{S}/ir/src/features.rs").read()
table = ir[ir.index("call_table! {\n    Gpio"):]
table = table[:table.index("\n}\n")]
for m in re.finditer(r"(\w+):\s*([^;]+);", table):
    for cap in m.group(2).split():
        feat[cap] = m.group(1)

# ---- the guarded runtime
g = src
g = g.replace("pub trait BoardHal {\n", "pub trait BoardHal {\n    const FEATURES: board_vm_ir::features::FeatureSet;\n", 1)
REFUSE = "Err(RuntimeError { ip, kind: RuntimeErrorKind::UnsupportedCapability })"
start = g.index("    fn call(&mut self, capability_id: u16, ip: usize)")
end = g.index("    /// Pop `b`, then `a`, and push `op(a, b)` as a `u32`.")
body = g[start:end]
count = 0
def block(m):
    global count
    count += 1
    f = feat[m.group(1)]
    return (f"            {m.group(1)} => {{\n                if !H::FEATURES.contains(board_vm_ir::features::Feature::{f}) {{\n"
            f"                    return {REFUSE};\n                }}\n")
body = re.sub(r"            (CAP_\w+) => \{\n", block, body)
def expr(m):
    global count
    count += 1
    f = feat[m.group(1)]
    return (f"            {m.group(1)} if !H::FEATURES.contains(board_vm_ir::features::Feature::{f}) => {REFUSE},\n"
            f"            {m.group(1)} => self.hal")
body = re.sub(r"            (CAP_\w+) => self\.hal", expr, body)
assert count == len(feat), (count, len(feat))
g = g[:start] + body + g[end:]

# the release arms
F = "board_vm_ir::features::Feature"
for kind, method, f in [("Gpio","gpio_close","Gpio"),("I2c","i2c_close","I2c"),("Spi","spi_close","Spi"),
                        ("Uart","uart_close","Uart"),("Can","can_close","Can"),
                        ("NetworkTcp","network_tcp_close","Tcp"),("NetworkUdp","network_udp_close","Udp")]:
    old = f"                HandleKind::{kind} => self.hal.{method}(slot.token),\n"
    assert g.count(old) == 1, kind
    g = g.replace(old, f"                HandleKind::{kind} if H::FEATURES.contains({F}::{f}) => self.hal.{method}(slot.token),\n")
old = "                HandleKind::Empty => Ok(()),\n            };\n            if note(closed) {"
assert g.count(old) == 1
g = g.replace(old, "                _ => Ok(()),\n            };\n            if note(closed) {")
for old, f in [("if self.pwm_driven.contains(pin) && note(self.hal.pwm_release(pin))", "Pwm"),
               ("if self.dac_driven.contains(pin) && note(self.hal.dac_release(pin))", "Dac"),
               ("if self.matrix_driven && note(self.hal.led_matrix_release())", "LedMatrix")]:
    assert g.count(old) == 1, old
    g = g.replace(old, old.replace("if ", f"if H::FEATURES.contains({F}::{f}) && ", 1))
old = "            if note(self.hal.network_udp_close(token)) {\n                self.pending_dns_udp = None;"
assert g.count(old) == 1
g = g.replace(old, f"            if H::FEATURES.contains({F}::Udp) && note(self.hal.network_udp_close(token)) {{\n                self.pending_dns_udp = None;")
open(f"{S}/runtime-guarded/src/lib.rs", "w").write(g)

# ---- a HAL that implements every method, generated from the trait
trait = src[src.index("pub trait BoardHal {"):]
trait = trait[:trait.index("\n}\n")]
sigs = re.findall(r"\n    fn (\w+)\(([^)]*)\)\s*(?:->\s*([^;{]+?))?\s*[;{]", trait)
PREFIX = [("gpio_","gpio"),("sleep_ms","time"),("pwm_","pwm"),("adc_","adc"),("dac_","dac"),("i2c_","i2c"),
          ("spi_","spi"),("uart_","uart"),("can_","can"),("rtc_","rtc"),("watchdog_","watchdog"),("storage_","storage"),
          ("network_tcp_","tcp"),("network_udp_","udp"),("network_wifi_","wifi"),("network_dns_","dns"),
          ("store_program","stored"),("led_matrix_","matrix"),("now_ms","clock"),("fault_stop","stop"),
          ("reboot_to_bootloader","boot")]
hw = sorted({name for _, name in PREFIX})
out = ["// Generated by gen.py from the BoardHal trait: every method implemented,",
       "// each calling an opaque, never-inlined hw_<feature> function.",
       "use board_vm_ir::CapabilitySet;", "use board_vm_runtime::*;", "use core::hint::black_box;", ""]
for h in hw:
    out += ["#[inline(never)]", f"fn hw_{h}(x: u32) -> u32 {{ black_box(black_box(x) ^ {hw.index(h) + 1}) }}", ""]
out += ["pub struct BenchHal;", "", "impl BoardHal for BenchHal {", "    const PIN_COUNT: u16 = 30;", "    //FEATURES"]
n = 0
for name, args, ret in sigs:
    args = " ".join(args.split())
    args = re.sub(r"\b_(\w+):", r"\1:", args).rstrip(", ")
    ret = (ret or "()").strip()
    which = next((h for p, h in PREFIX if name.startswith(p)), None)
    n += 1
    if name == "capabilities":
        b = "//CAPS"
    elif name == "bus_lines":
        b = "BusLines::NONE"
    elif name == "supports_bootloader_reboot":
        b = "false"
    elif name == "fault_stop":
        b = "hw_stop(0) != 0"
    elif name == "now_ms":
        b = "hw_clock(0)"
    else:
        assert which, name
        call = f"hw_{which}({n})"
        ok = {"Result<(), HalError>": "()", "Result<u32, HalError>": "v", "Result<u16, HalError>": "v as u16",
              "Result<u8, HalError>": "v as u8", "Result<bool, HalError>": "v & 1 != 0",
              "Result<Level, HalError>": "if v & 1 != 0 { Level::High } else { Level::Low }",
              "Result<ByteBuffer, HalError>": "ByteBuffer::empty()"}[ret]
        b = f"let v = {call}; if v == 0 {{ Err(HalError::BoardFault) }} else {{ Ok({ok}) }}"
    out += [f"    #[allow(unused_variables)]", f"    fn {name}({args}) -> {ret} {{ {b} }}"]
out += ["}"]
hal = "\n".join(out)

ALL = "board_vm_ir::CapabilitySet::blink_mvp().with_pwm().with_adc().with_dac().with_i2c().with_spi().with_uart().with_can().with_rtc().with_watchdog().with_storage().with_network_tcp().with_network_udp().with_network_wifi().with_network_dns().with_led_matrix()"
BLINK = "board_vm_ir::CapabilitySet::blink_mvp()"
FALL = "    const FEATURES: board_vm_ir::features::FeatureSet = board_vm_ir::features::FeatureSet::from_bits((1 << 20) - 1);"
FBLINK = "    const FEATURES: board_vm_ir::features::FeatureSet = board_vm_ir::features::FeatureSet::from_bits(0b11001);"
MAIN = '''#![no_std]
#![no_main]
mod hal;
use board_vm_runtime::Runtime;
use core::hint::black_box;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! { loop {} }

static CODE: [u8; 64] = [0; 64];

#[no_mangle]
pub extern "C" fn _start() -> ! {
    let mut runtime = Runtime::<hal::BenchHal, 16, 8>::new(hal::BenchHal);
    loop {
        let code: &[u8] = black_box(&CODE);
        let report = runtime.run_code(code, black_box(1000));
        let released = runtime.release_all();
        black_box((report.is_ok(), released.is_ok()));
    }
}
'''
for name, rt, caps, features in [("plain-all", "plain", ALL, ""), ("guarded-all", "guarded", ALL, FALL),
                                 ("plain-blink", "plain", BLINK, ""), ("guarded-blink", "guarded", BLINK, FBLINK)]:
    d = f"{S}/image-{name}"
    os.makedirs(f"{d}/src", exist_ok=True)
    open(f"{d}/Cargo.toml", "w").write(f'''[package]
name = "image-{name}"
version = "0.1.0"
edition = "2021"
[dependencies]
board-vm-runtime = {{ path = "../runtime-{rt}" }}
board-vm-ir = {{ path = "../ir" }}
[profile.release]
opt-level = "s"
panic = "abort"
lto = true
codegen-units = 1
[workspace]
''')
    open(f"{d}/src/hal.rs", "w").write(hal.replace("//CAPS", caps).replace("    //FEATURES", features))
    open(f"{d}/src/main.rs", "w").write(MAIN)
print("arms guarded:", count, "methods:", len(sigs))
