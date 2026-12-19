use qoin_primitives::{asert::*, hash, header::*, monetary::*, q_lut::Q_LUT, tape_b::*};
#[test]
fn lookup() {
    assert_eq!(
        hex::encode(hash(&[&Q_LUT
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect::<Vec<_>>()])),
        "d963dd8b013a6a363458221d439dae2598293065340545ed31fecdf035513a04"
    );
}
#[test]
fn header() {
    let mut h = reference_genesis();
    assert_eq!(
        hex::encode(h.block_id()),
        "7c47876837ff5008f1156a6b7b210de8a228df2ef6952a296a3483d6090b8609"
    );
    h.nonce = 0x0102030405060708;
    let b = h.to_bytes();
    assert_eq!(&b[96..], &[8, 7, 6, 5, 4, 3, 2, 1]);
    assert_eq!(TapeAHeader::parse(&b, MAINNET_MAGIC), Some(h));
    assert!(TapeAHeader::parse(&b, TESTNET_MAGIC).is_none());
    for n in 0..104 {
        assert!(TapeAHeader::parse(&b[..n], MAINNET_MAGIC).is_none())
    }
    assert!(TapeAHeader::parse(&[b.as_slice(), &[1]].concat(), MAINNET_MAGIC).is_none());
    for i in [0, 4, 7, 88] {
        let mut bad = b;
        bad[i] ^= 1;
        assert!(TapeAHeader::parse(&bad, MAINNET_MAGIC).is_none())
    }
}
#[test]
fn audio() {
    let id = reference_genesis().block_id();
    let mut wav = vec![];
    write_wav(&mut wav, &id, 1).unwrap();
    let samples: Vec<_> = wav[44..60]
        .chunks_exact(2)
        .map(|s| i16::from_le_bytes(s.try_into().unwrap()))
        .collect();
    assert_eq!(
        samples,
        [0, 0, 128, 128, 257, 257, 385, 385]
    );
    assert_eq!(
        hex::encode(hash(&[&wav[44..]])),
        "9689b6a7ec6529187e2f60c1b9c378c2d0bba54aa515e273dc8cc13210e1f0a7"
    );
    assert_eq!(
        hex::encode(hash(&[&wav])),
        "810b63204f7097b799457c8877bcf5029fee756831520936624f1b630b28a050"
    );
}
#[test]
fn tape_b() {
    let id = reference_genesis().block_id();
    let (b, d) = record(&id, &[0; 32]);
    assert_eq!(
        hex::encode(d),
        "19a5afaf5d8cfde7552fb476b7ffd7d1f16b4c401f8f75c148921772b6f55ff8"
    );
    assert_eq!(validate_record(&b, &id, &[0; 32]), Some(d));
    assert!(validate_record(&b[..131], &id, &[0; 32]).is_none());
    for i in [0, 2, 4, 8, 12, 44, 76, 84, 92, 96, 100, 131] {
        let mut bad = b;
        bad[i] ^= 1;
        assert!(validate_record(&bad, &id, &[0; 32]).is_none())
    }
}
#[test]
fn six_asert() {
    let anchor = U256([u64::MAX, u64::MAX, u64::MAX, (1 << 44) - 1]);
    let max = U256([u64::MAX, u64::MAX, u64::MAX, (1 << 48) - 1]);
    let cases = include_str!("../../../test-vectors/asert.txt");
    assert_eq!(cases.lines().count(), 6);
    for row in cases.lines() {
        let v: Vec<_> = row.split_whitespace().collect();
        let actual = next_asert_target(anchor, v[0].parse().unwrap(), v[1].parse().unwrap(), max);
        assert_eq!(hex::encode(actual.to_be_bytes()), v[2], "{row}");
    }
}
#[test]
fn issuance() {
    assert_eq!(display(block_subsidy_atoms(0)), "13.37013370");
    assert_eq!(display(MAX_SUPPLY_ATOMS), "33000000.08241991");
    let total: u64 = (0..=TERMINAL_HEIGHT).map(block_subsidy_atoms).sum();
    assert_eq!(total, MAX_SUPPLY_ATOMS);
    assert_eq!(
        total - block_subsidy_atoms(0),
        MAX_SUPPLY_ATOMS - INITIAL_REWARD_ATOMS
    );
    assert_eq!(
        block_subsidy_atoms(TERMINAL_HEIGHT - 1),
        qoin_primitives::monetary::mainnet::EPOCH_REWARDS[72]
    );
    assert_eq!(block_subsidy_atoms(TERMINAL_HEIGHT), 11_098_978_495);
    assert_eq!(block_subsidy_atoms(TERMINAL_HEIGHT + 1), 0);
    assert_eq!(block_subsidy_atoms(u64::MAX), 0);
    assert!(!validate_outputs(0, 0, &[INITIAL_REWARD_ATOMS, 1]));
    assert!(!validate_outputs(0, u64::MAX, &[0]));
    assert!(!validate_outputs(0, 0, &[u64::MAX, 1]));
    assert!(validate_outputs(0, 1, &[INITIAL_REWARD_ATOMS, 1]));
}
#[test]
fn full_stream() {
    #[derive(Default)]
    struct Sink {
        bytes: usize,
        peak: usize,
    }
    impl std::io::Write for Sink {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.bytes += b.len();
            self.peak = self.peak.max(b.len());
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut s = Sink::default();
    write_wav(&mut s, &reference_genesis().block_id(), 300).unwrap();
    assert_eq!(s.bytes, 57_600_044);
    assert!(s.peak <= 4096);
    assert!(write_wav(&mut s, &[0; 32], u32::MAX).is_err());
}

#[test]
fn waveform_halves_equal_full_export() {
    let seed = [77; 32];
    let mut wav = Vec::new();
    write_wav(&mut wav, &seed, 300).unwrap();
    let (a, b) = wav[44..].split_at(28_800_000);
    assert_eq!(hash(&[a]), WaveHalf::full(seed, false));
    assert_eq!(hash(&[b]), WaveHalf::full(seed, true));
}

#[test]
fn frostsynchronization_is_identical_and_not_the_identity() {
    let a = TrackWave::new(&[0; 32]);
    let b = TrackWave::new(&[77; 32]);
    let mut sync = Vec::new();
    for n in 0..4 * SAMPLE_RATE {
        let frame = a.frame(n);
        assert_eq!(frame, a.frame(296 * SAMPLE_RATE + n));
        assert_eq!(frame, b.frame(n));
        assert_eq!(frame, b.frame(296 * SAMPLE_RATE + n));
        assert_eq!(frame[0], frame[1]);
        for sample in frame {
            sync.extend_from_slice(&sample.to_le_bytes());
        }
    }
    assert_eq!(hex::encode(hash(&[&sync])),
        "5f2899a831b149a1b93cc0e9ede1627c95c18a1f93fe6cc61b1ebfc295abce5c");
    assert_ne!(a.frame(4 * SAMPLE_RATE), b.frame(4 * SAMPLE_RATE));
    assert_eq!(a.frequencies(0), (40_000_000_000, 40_000_000_000));
    assert_eq!(a.frequencies(4), (174_000_000_000, 178_000_000_000));
    assert_eq!(a.frequencies(77), (174_000_000_000, 181_830_000_000));
    assert_eq!(a.frequencies(150), (174_000_000_000, 184_100_000_000));
}

#[test]
fn tape_b_record_depends_on_whole_waveform() {
    use qoin_primitives::tape_b::{pcm_digest, write_pcm, RECORD_VERSION};
    use sha3::{Digest, Sha3_256};
    let (a, b) = ([1u8; 32], [2u8; 32]);
    // The first second is pure 40 Hz sync and identical for every seed.
    let first = |id: &[u8; 32]| {
        let mut h = Sha3_256::new();
        write_pcm(&mut h, id, 1).unwrap();
        <[u8; 32]>::from(h.finalize())
    };
    assert_eq!(first(&a), first(&b));
    assert_ne!(pcm_digest(&a), pcm_digest(&b));
    let (ra, _) = record(&a, &[0; 32]);
    let (rb, _) = record(&b, &[0; 32]);
    assert_eq!(&ra[0..2], &RECORD_VERSION.to_le_bytes());
    assert_ne!(ra[100..132], rb[100..132]);
    assert_eq!(&ra[100..132], &pcm_digest(&a));
}
