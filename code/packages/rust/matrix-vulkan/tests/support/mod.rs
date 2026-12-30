use std::{
    ffi::OsStr,
    fs::File,
    io::{BufReader, BufWriter, Read, Write},
};

pub fn replay_corpus(
    source: &OsStr,
    expected_setting: &str,
    observed_setting: &str,
    mut dispatch: impl FnMut(u32, [&[u8]; 2]) -> Vec<u8>,
) {
    let expected = std::env::var_os(expected_setting).expect("expected words path");
    let observed = std::env::var_os(observed_setting).expect("observed words path");
    let mut corpus = BufReader::new(File::open(source).unwrap());
    let mut oracle = BufReader::new(File::open(expected).unwrap());
    let mut output = BufWriter::new(
        File::options()
            .write(true)
            .create_new(true)
            .open(observed)
            .unwrap(),
    );
    let mut counts = Vec::new();
    loop {
        let mut length = [0; 4];
        if corpus.read(&mut length[..1]).unwrap() == 0 {
            break;
        }
        corpus.read_exact(&mut length[1..]).unwrap();
        let count = u32::from_le_bytes(length);
        assert!((1..=65_536).contains(&count));
        let extent = count as usize * 4;
        let mut lhs = vec![0; extent];
        let mut rhs = vec![0; extent];
        corpus.read_exact(&mut lhs).unwrap();
        corpus.read_exact(&mut rhs).unwrap();
        let received = dispatch(count, [&lhs, &rhs]);
        oracle.read_exact(&mut lhs).unwrap();
        assert_eq!(received.len(), extent);
        if let Some(offset) = received
            .iter()
            .zip(&lhs)
            .position(|(actual, expected)| actual != expected)
        {
            panic!(
                "binary32 oracle mismatch at dispatch {}, byte {offset}",
                counts.len()
            );
        }
        output.write_all(&received).unwrap();
        counts.push(count);
    }
    assert_eq!(oracle.read(&mut [0]).unwrap(), 0);
    assert!(counts.contains(&65) && counts.contains(&65_536));
    output.flush().unwrap();
    println!(
        "Vulkan corpus: {} bit-exact F32 words over {counts:?}",
        counts.iter().sum::<u32>()
    );
}
