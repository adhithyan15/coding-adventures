# ASCII scalar specialization: local diagnostic protocol

This is exploratory evidence, not a complete archival artifact or an approved
reusable benchmark package. Binary files remain in the execution workspace.
Sources, compiler/flags, binary hashes, raw compressed samples and per-cell
ranges/run medians are retained. Setup is excluded; inputs are reused and warm.
The shared host, frequency and isolation are uncontrolled; no significance,
coverage or population pooling claim is made.

A is the retained CPU-block baseline source `006a49d06668570232b52958c2d200aec4194fda`;
B is the ASCII scalar source `0110c8ac7347aa252dd837015c549c717f014703`. Both use Rust 1.100.0,
x86-64 baseline, overflow checks enabled, debug assertions disabled and no trace
feature. Build from each source's Rust workspace:

```sh
RUSTFLAGS='-C target-cpu=x86-64' cargo test --locked -p safex-vm --release --test cpu_blocks --no-run --config profile.release.overflow-checks=true --config profile.release.debug-assertions=false --message-format=json
```

Resolve actual native executables and library/dependency archives from Cargo's
JSON, then run the three public CPU tests, release `literal::tests` and
`cpu_blocks::tests` under the same flags. Independently inspect the linked
kernel with `objdump -d -C`; the inspected matching kernel remains SSE2.
Compile the host-only harness below with edition 2021, optimization 3,
`target-cpu=x86-64`, overflow checks enabled, debug assertions disabled, resolved
`--extern safex_vm` and `--extern regex` libraries and their dependency directory.
Pin one permitted CPU and run B-A-A-B serially without another heavy workspace
task. Each executable produces seven samples per cell, with reversed mode order
on alternating samples; retain all four runs. Each variant therefore has 14
samples per cell. The raw files are gzip-compressed with zero mtime.

Receipts come from a separate untimed reported invocation. At both of these
sources, ordinary and detailed queries share the same matcher strategy; this
must be rechecked after any output-sensitive optimization. A report does not
trace another invocation. There are no hardware counters or execution traces.
Rust regex 1.13.1 can use its own runtime ISA dispatch and has a different
resource/output contract. The host timer/output below are diagnostic application
services; none is added to the VM. Harness SHA-256:
`3e006698a26208753a5381b15183a575b8e902a19d132d0c46cc405016f6fac7`.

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
