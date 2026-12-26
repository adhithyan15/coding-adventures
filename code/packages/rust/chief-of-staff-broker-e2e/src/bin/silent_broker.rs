//! A broker that never says `Ready` (issue 22645). It reads what it is sent
//! and then stays, even once its stdin closes, so only a kill ends it: a
//! test that finds it gone knows the supervisor ended it.

#![forbid(unsafe_code)]

fn main() {
    let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
    loop {
        std::thread::park();
    }
}
