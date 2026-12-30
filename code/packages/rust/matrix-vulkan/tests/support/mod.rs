use std::{
    ffi::OsStr,
    fs::File,
    io::{BufReader, BufWriter, Read, Write},
};

pub fn replay_corpus<const INPUTS: usize>(
    source: &OsStr,
    expected_setting: &str,
    observed_setting: &str,
    mut dispatch: impl FnMut(u32, [&[u8]; INPUTS]) -> Vec<u8>,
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
        let mut inputs: [Vec<u8>; INPUTS] = std::array::from_fn(|_| vec![0; extent]);
        for column in &mut inputs {
            corpus.read_exact(column).unwrap();
        }
        let received = dispatch(count, inputs.each_ref().map(Vec::as_slice));
        let expected = &mut inputs[0];
        oracle.read_exact(expected).unwrap();
        assert_eq!(received.len(), extent);
        if let Some(offset) = received
            .iter()
            .zip(expected.iter())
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
