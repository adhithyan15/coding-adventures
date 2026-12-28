# Held outcome-only query diagnostic

This candidate is held. Do not infer release readiness from functional checks
or the wrong-length wins. Compare against the retained ASCII scalar baseline;
the earlier comparison against the older scalar implementation is insufficient.

The baseline is source `0110c8ac7347aa252dd837015c549c717f014703`, whose harness
and build protocol are retained in `../ascii-scalar-v1/PROTOCOL.md`. The candidate
is `d7cbf9bf204528660c25ee722ef3131f1c72214b`. Both use Rust 1.100.0, x86-64
baseline, opt-level 3, overflow checks on, debug assertions off, no trace feature.
Build candidate CPU and length-rejection integration tests with the same release
flags as that baseline, then run them and the literal, length-rejection fault,
and mismatch-mask unit models before timing. Resolve libraries from Cargo JSON.
Compile the host-only harness below with the baseline protocol's rustc flags
and corresponding candidate libraries. Timed calls are ordinary `find` queries.

Use one permitted CPU, serial B-A-A-B execution, no other heavy workspace task,
100 warmups, 256-call calibration, target about 12 ms per sample clamped to
64..500000 calls, seven samples per cell/run and alternating mode order. These
are exploratory synthetic warm-input measurements; no corpus population,
compilation-cost, significance or optimality result follows. Raw files use gzip
mtime zero; manifest records both compressed and uncompressed hashes. Native
binary hashes are historical records; binaries are not shipped in this bundle.

Candidate receipts are separate untimed `find_observed` calls representing the
ordinary strategy, with their results checked against detailed reference calls.
Baseline receipts are separate `find_reported` calls, at a version where ordinary
and detailed queries share the strategy. No receipt traces a timed invocation.
The regex comparator has a different output/resource contract and may perform
its own runtime ISA dispatch. No hardware trace is claimed.

Candidate harness SHA-256: `24915f4e94056ffd19ac74a6dcbcdf6debfa83a3b629f19afc7d038b9895a9ec`.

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
     let (blocks,scalar,rejected)=if j==3{(0,0,false)}else{let observed=ps[j].find_observed(&text);assert_eq!(observed.result,expected.result);let report=observed.execution;(report.cpu_block_calls(),report.bulk_scalar_tests(),report.bulk_length_rejected())};
     println!("{{\"length\":{length},\"case\":\"{case}\",\"mode\":\"{}\",\"sample\":{sample},\"iterations\":{},\"elapsed_ns\":{},\"block_calls\":{},\"scalar_tests\":{},\"length_rejected\":{}}}",["reference","scalar","blocks","regex"][j],ns[j],elapsed.as_nanos(),blocks,scalar,rejected);
    }
   }
  }
 }
}

```
