# Local literal diagnostic: historical protocol

This is a single-host exploratory measurement, not an archival paper artifact
or an approved reusable benchmark package. The binary files remain in the
execution workspace; the package retains source identities, hashes, protocol,
raw samples and disassembly. Rebuilt binary hashes can depend on paths and
other toolchain inputs. Do not interpret the synthetic cells as corpus coverage.

Build source commit `006a49d06668570232b52958c2d200aec4194fda` with Rust 1.100.0:

```sh
RUSTFLAGS='-C target-cpu=x86-64' cargo test --locked -p safex-vm --release --test cpu_blocks --no-run --config profile.release.overflow-checks=true --config profile.release.debug-assertions=false --message-format=json
```

Run from the Rust workspace. Resolve the actual `cpu_blocks` executable and
`safex_vm`/`regex` library artifacts from Cargo's JSON, retaining their dependency
archives/metadata. Run the executable's three conformance tests, then the release
`literal::tests` and `cpu_blocks::tests` library filters under the same flags.
Inspect the linked private kernel with `objdump -d -C`. Record compiler, target,
source, binary and dependency identities independently of per-call reports.

Compile the host-only diagnostic below with edition 2021, optimization level 3,
`target-cpu=x86-64`, `overflow-checks=yes`, `debug-assertions=no`, the resolved
`--extern safex_vm` and `--extern regex` libraries, and their dependency directory.
Pin it to one permitted CPU; run without another heavy workspace process. The
host timer and output here are diagnostic application services, not VM services.
The exact source SHA-256 is `3e006698a26208753a5381b15183a575b8e902a19d132d0c46cc405016f6fac7`.

Receipts in the raw rows come from a separate untimed **reported** invocation,
not instrumentation of the timed ordinary call. At this source checkpoint both
queries use the same executor. This correspondence must be rechecked if ordinary
and reported queries later select different strategies. There is no hardware
trace/counter record. Rust regex can use its own runtime ISA dispatch.

The harness checks spans and SafeX logical usage before timing. Setup and output
are excluded; 100-call warmup and 256-call calibration precede seven samples,
with reversed mode order on alternate samples. Reused inputs describe warm
steady-state behavior. Calibration is capped, samples share a cloud host, and
frequency/isolation are uncontrolled. No significance or population pooling is
claimed. Preserve per-cell median and range; publish regressions as well as hits.

```rust
// Local diagnostic harness: clocks/I/O live outside the reusable VM.
// Preparation is excluded. No corpus coverage, aggregate speed or ISA claim.
use safex_vm::{CheckedPattern,CpuBulkOptions,ExecutionMode,Extent,Ir,Limits,PlanLimits};
use std::{hint::black_box,time::{Duration,Instant}};
fn prepare(literal:&str,mode:ExecutionMode,blocks:bool)->CheckedPattern {
 let mut ir=Ir::new(); let root=ir.literal(literal);
 let mut p=CheckedPattern::compile(&ir.finish(root,Extent::WholeText),Limits::default()).unwrap();
 p.prepare_bulk_plan(PlanLimits::default()).unwrap();
 p.set_cpu_bulk_options(CpuBulkOptions{allow_blocks:blocks});
 p.set_execution_mode(mode).unwrap();p
}
fn run(p:&CheckedPattern,text:&str,n:u64)->Duration {
 let start=Instant::now();
 for _ in 0..n {black_box(black_box(p).find(black_box(text)).unwrap());}
 start.elapsed()
}
fn run_regex(p:&regex::Regex,text:&str,n:u64)->Duration {
 let start=Instant::now();
 for _ in 0..n {black_box(black_box(p).find(black_box(text)));}
 start.elapsed()
}
fn main(){
 for length in [8,16,17,32,64,256,1024] {
  let literal:String=(0..length).map(|i|(b'a'+(i%23)as u8)as char).collect();
  let ps=[prepare(&literal,ExecutionMode::Reference,false),prepare(&literal,ExecutionMode::BulkRequired,false),prepare(&literal,ExecutionMode::BulkRequired,true)];
  let regex=regex::Regex::new(&format!("\\A{literal}\\z")).unwrap();
  let mut inputs=vec![("hit",literal.clone()),("short",literal[..length-1].to_owned()),("long",format!("{literal}a"))];
  for (name,at) in [("early",0),("middle",length/2),("late",length-1)] {
   let mut s=literal.clone();s.replace_range(at..at+1,"Z");inputs.push((name,s));
  }
  let at=length/2;let mut unicode=literal.clone();unicode.replace_range(at..at+1,"🙂");inputs.push(("unicode",unicode));
  for (case,text) in inputs {
   let expected=ps[0].find_reported(&text);
   for p in &ps[1..] {let got=p.find_reported(&text);assert_eq!((&got.result,got.usage),(&expected.result,expected.usage));}
   assert_eq!(regex.find(&text).map(|m|(m.start(),m.end())), expected.result.as_ref().unwrap().as_ref().map(|m|(m.span.start,m.span.end)));
   for p in &ps {run(p,&text,100);}run_regex(&regex,&text,100);
   let mut ns=[0u64;4];
   for (j,p) in ps.iter().enumerate(){let d=run(p,&text,256).as_nanos().max(1);ns[j]=((12_000_000u128*256/d)as u64).clamp(64,500_000);}
   ns[3]=((12_000_000u128*256/run_regex(&regex,&text,256).as_nanos().max(1))as u64).clamp(64,500_000);
   for sample in 0..7 {
    // Alternate the mode order to reduce a single fixed ordering effect.
    for k in 0..4 {let j=if sample%2==0{k}else{3-k};let elapsed=if j==3{run_regex(&regex,&text,ns[j])}else{run(&ps[j],&text,ns[j])};
     let (blocks,scalar)=if j==3{(0,0)}else{let report=ps[j].find_reported(&text).execution;(report.cpu_block_calls(),report.bulk_scalar_tests())};
     println!("{{\"length\":{length},\"case\":\"{case}\",\"mode\":\"{}\",\"sample\":{sample},\"iterations\":{},\"elapsed_ns\":{},\"block_calls\":{},\"scalar_tests\":{}}}",["reference","scalar","blocks","regex"][j],ns[j],elapsed.as_nanos(),blocks,scalar);
    }
   }
  }
 }
}
```
