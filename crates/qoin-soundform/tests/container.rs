//! The real first block of the QOIN candidate (scripts/rc-genesis.hex) is the
//! main fixture. It was mined and sealed, and never launched.
use qoin_primitives::{hash, header::HEADER_SIZE};
use qoin_soundform::{
    container::{Codec, Container, Header, HEADER_BYTES, MAX_SIGNATURES},
    flac, opus, sound, verify, Hash,
};
use std::{collections::BTreeMap, sync::LazyLock};

const VECTOR: &str = include_str!("../../../test-vectors/soundform-container-v1.txt");

fn vector() -> BTreeMap<&'static str, Vec<u8>> {
    VECTOR
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.split_once(' ').unwrap())
        .map(|(k, v)| (k, hex::decode(v).unwrap()))
        .collect()
}
fn genesis() -> Vec<u8> {
    hex::decode(include_str!("../../../scripts/rc-genesis.hex").trim()).unwrap()
}
fn rehearsal() -> Vec<u8> {
    include_bytes!(
        "../../../android/tests/fixtures/rehearsal/000000-83fb448cdc7c051423771346234764d038fe138512a107333087a2c9e4085ae4.blk"
    )
    .to_vec()
}
static PLAIN: LazyLock<Container> = LazyLock::new(|| Container::from_block(&genesis()).unwrap());
static FLAC: LazyLock<Vec<u8>> = LazyLock::new(|| flac::encode(&PLAIN.header.seed).unwrap());
static OPUS: LazyLock<Vec<u8>> = LazyLock::new(|| opus::encode(&PLAIN.header.seed).unwrap());

/// Recompute the damage check, as someone forging a file would.
fn reseal(mut raw: Vec<u8>) -> Vec<u8> {
    let body = raw.len() - 32;
    let sum = hash(&[b"FROSTCHAIN/CONTAINER/FILE/1", &raw[..body]]);
    raw[body..].copy_from_slice(&sum);
    raw
}
fn refused(c: &Container) -> &'static str {
    verify(&Container::parse(&c.bytes()).unwrap()).unwrap_err()
}
/// FLAC of any samples, packed differently from the crate's own encoder.
fn pack(samples: &[i32], block: usize) -> Vec<u8> {
    use flacenc::{component::BitRepr, error::Verify};
    let mut config = flacenc::config::Encoder::default();
    config.subframe_coding.use_lpc = false;
    let config = config.into_verified().unwrap();
    let source = flacenc::source::MemSource::from_samples(samples, 2, 16, sound::RATE);
    let mut sink = flacenc::bitsink::ByteSink::new();
    flacenc::encode_with_fixed_block_size(&config, source, block)
        .unwrap()
        .write(&mut sink)
        .unwrap();
    sink.into_inner()
}
fn samples(seed: &Hash) -> Vec<i32> {
    let track = qoin_primitives::tape_b::TrackWave::new(seed);
    (0..sound::SECONDS)
        .flat_map(|n| sound::second(&track, n))
        .map(i32::from)
        .collect()
}

#[test]
fn golden_vector() {
    let v = vector();
    assert_eq!(v["block"], genesis());
    assert_eq!(PLAIN.bytes(), v["container"]);
    assert_eq!(PLAIN.id()[..], v["id"]);
    assert_eq!(PLAIN.header.fingerprint()[..], v["fingerprint"]);
    let h = &PLAIN.header;
    for (key, value) in [
        ("network", h.network),
        ("block_id", h.block),
        ("seed", h.seed),
        ("tape_a", h.parts[0]),
        ("tape_b", h.parts[1]),
        ("continuity", h.parts[2]),
    ] {
        assert_eq!(value[..], v[key], "{key}");
    }
    assert_eq!(h.network, qoin_consensus::mainnet_id());
    assert_eq!(Container::parse(&v["container"]).unwrap(), *PLAIN);
}

#[test]
fn both_cuts_match_the_waveform_consensus_uses() {
    use qoin_primitives::tape_b::WaveHalf;
    for block in [genesis(), rehearsal()] {
        let c = Container::from_block(&block).unwrap();
        let d = sound::digests(&c.header.seed);
        assert_eq!(
            d.halves,
            [false, true].map(|second| WaveHalf::full(c.header.seed, second))
        );
        assert_eq!(d.parts, c.header.parts);
        assert_eq!(d.parts[2], sound::CONTINUITY);
        assert!(verify(&c).unwrap().block_checked);
    }
}

#[test]
fn damage_is_always_noticed() {
    let mut c = PLAIN.clone();
    c.sign(
        qoin_crypto::ML,
        &qoin_crypto::create(qoin_crypto::ML).unwrap(),
    )
    .unwrap();
    c.attach(Codec::Opus, vec![7; 50]).unwrap();
    let raw = c.bytes();
    assert_eq!(Container::parse(&raw).unwrap(), c);
    for n in 0..raw.len() {
        assert!(Container::parse(&raw[..n]).is_err());
        let mut bad = raw.clone();
        bad[n] ^= 1 << (n % 8);
        assert!(Container::parse(&bad).is_err(), "byte {n}");
    }
    let extra = reseal([&raw[..], &[0]].concat());
    assert_eq!(
        Container::parse(&extra),
        Err("extra bytes in the container")
    );
}

#[test]
fn a_forged_header_is_refused() {
    // Every header byte, with the damage check made right again.
    let raw = PLAIN.bytes();
    for n in 0..HEADER_BYTES {
        let mut bad = raw.clone();
        bad[n] ^= 1;
        let bad = reseal(bad);
        // Digests are slow to rebuild, so one byte of each field gets the full check.
        let Ok(c) = Container::parse(&bad) else {
            continue;
        };
        assert_ne!(c.id(), PLAIN.id(), "byte {n}");
        if n % 32 == 16 || n == 48 {
            assert!(verify(&c).is_err(), "byte {n}");
        }
    }
    type Change = fn(&mut Header);
    let changes: [(Change, &str); 5] = [
        (
            |h| h.network = qoin_consensus::rehearsal_id(),
            "block belongs to another network",
        ),
        (|h| h.height = 1, "header doesn't describe this block"),
        (
            |h| h.previous = [1; 32],
            "header doesn't describe this block",
        ),
        (|h| h.block = [1; 32], "header doesn't describe this block"),
        (
            |h| h.parts[0] = [1; 32],
            "Soundform fingerprint doesn't match its seed",
        ),
    ];
    for (change, why) in changes {
        let mut c = PLAIN.clone();
        change(&mut c.header);
        assert_eq!(refused(&c), why);
    }
    // A consistent track that belongs to another block.
    let mut c = PLAIN.clone();
    c.header.seed = [9; 32];
    c.header.parts = sound::digests(&[9; 32]).parts;
    assert_eq!(refused(&c), "Soundform belongs to another block");
}

#[test]
fn unknown_versions_and_codecs_are_refused() {
    let raw = PLAIN.bytes();
    for (at, value, why) in [
        (4, 2, "unsupported container version"),
        (6, 2, "the canonical codec must be lossless"), // Opus
        (6, 3, "unknown codec"),
        (8, 2, "unknown Soundform profile"),
        (10, 2, "unknown payload kind"),
        (HEADER_BYTES, 2, "payload flag"),
    ] {
        let mut bad = raw.clone();
        bad[at] = value;
        assert_eq!(Container::parse(&reseal(bad)).unwrap_err(), why);
    }
}

#[test]
fn blocks_that_dont_fit_are_refused() {
    let mut raw = genesis();
    raw[HEADER_SIZE] ^= 1; // the miner, which the wave seed covers
    assert_eq!(
        Container::from_block(&raw),
        Err("block header doesn't commit to this Soundform")
    );
    let mut raw = genesis();
    raw[144..176].fill(0);
    assert_eq!(Container::from_block(&raw), Err("block is not sealed"));
    let mut raw = genesis();
    raw[..4].copy_from_slice(b"QDEV");
    assert!(Container::from_block(&raw).is_err());
    assert!(Container::from_block(&genesis()[..100]).is_err());
    assert!(Container::from_block(&[]).is_err());
}

#[test]
fn signatures() {
    use qoin_crypto::{create, lock, public, ML, ML65, SLH128, SLH192};
    let mut c = PLAIN.clone();
    let mut locks = vec![];
    for suite in [ML65, SLH128, SLH192, ML] {
        let key = create(suite).unwrap();
        locks.push((suite, lock(suite, &public(suite, &key).unwrap()).unwrap()));
        c.sign(suite, &key).unwrap();
        c.sign(suite, &key).unwrap(); // again replaces it
    }
    locks.sort();
    assert_eq!(c.signatures().len(), MAX_SIGNATURES);
    assert!(c.sign(ML, &create(ML).unwrap()).is_err());
    assert_eq!(
        verify(&Container::parse(&c.bytes()).unwrap())
            .unwrap()
            .signers,
        locks
    );

    // They cover the ID alone, so dropping the block keeps them valid.
    let mut pruned = c.clone();
    pruned.prune_payload();
    let report = verify(&Container::parse(&pruned.bytes()).unwrap()).unwrap();
    assert_eq!(
        (report.signers, report.block_checked, report.id),
        (locks, false, c.id())
    );

    // Moved to another container, none of them holds.
    let raw = c.bytes();
    let mut other = Container::from_block(&rehearsal())
        .unwrap()
        .header
        .bytes()
        .to_vec();
    other.push(0);
    other.extend(&raw[HEADER_BYTES + 1 + genesis().len()..]);
    assert_eq!(
        verify(&Container::parse(&reseal(other)).unwrap()),
        Err("invalid signature")
    );

    // One signature twice, or two in the wrong order.
    let mut one = PLAIN.clone();
    one.sign(ML, &create(ML).unwrap()).unwrap();
    let raw = one.bytes();
    let at = HEADER_BYTES + 1 + genesis().len();
    let twice = [
        &raw[..at],
        &[2],
        &raw[at + 1..raw.len() - 33],
        &raw[at + 1..raw.len() - 33],
        &raw[raw.len() - 33..],
    ];
    assert_eq!(
        Container::parse(&reseal(twice.concat())),
        Err("signatures are repeated or out of order")
    );
}

#[test]
fn flac_must_hold_every_sample() {
    let seed = PLAIN.header.seed;
    let mut c = PLAIN.clone();
    c.attach(Codec::Flac, FLAC.clone()).unwrap();
    let c = Container::parse(&c.bytes()).unwrap();
    assert!(verify(&c).unwrap().flac);
    assert_eq!(c.id(), PLAIN.id(), "audio is outside the ID");

    let mut pcm = samples(&seed);
    let other = pack(&pcm, 4096);
    assert_ne!(other, *FLAC);
    flac::verify(&other, &seed).unwrap();
    assert_eq!(
        flac::verify(&other, &[9; 32]),
        Err("audio differs from the Soundform")
    );

    let last = pcm.len() - 1;
    pcm[last] ^= 1;
    assert_eq!(
        flac::verify(&pack(&pcm, 4608), &seed),
        Err("audio differs from the Soundform")
    );
    pcm[last] ^= 1;
    assert!(flac::verify(&pack(&pcm[..last - 1], 4608), &seed).is_err());
    pcm.extend([0, 0]);
    assert!(flac::verify(&pack(&pcm, 4608), &seed).is_err());
    assert!(flac::verify(&FLAC[..FLAC.len() - 1], &seed).is_err());
    assert!(flac::verify(&[&FLAC[..], b"tail"].concat(), &seed).is_err());
}

#[test]
fn opus_is_only_a_listening_copy() {
    let seed = PLAIN.header.seed;
    let mut c = PLAIN.clone();
    c.attach(Codec::Opus, OPUS.clone()).unwrap();
    let report = verify(&Container::parse(&c.bytes()).unwrap()).unwrap();
    assert!(report.opus.unwrap() > opus::SIMILAR && !report.flac);
    assert!(report.opus.unwrap() < 1.0, "Opus changes samples");

    // It is refused where lossless audio belongs, and so is another track.
    c.strip_audio();
    c.attach(Codec::Flac, OPUS.clone()).unwrap();
    assert_eq!(refused(&c), "not a readable FLAC file");
    c.strip_audio();
    c.attach(Codec::Opus, opus::encode(&[9; 32]).unwrap())
        .unwrap();
    assert_eq!(refused(&c), "Opus copy is not this Soundform");
    assert!(opus::similarity(&OPUS[..OPUS.len() / 2], &seed).is_err());
    assert!(opus::similarity(&[&OPUS[..], &OPUS[..]].concat(), &seed).is_err());
}

#[test]
fn every_tone_survives_opus() {
    // One seed for each solfeggio tone.
    std::thread::scope(|s| {
        for part in 0..3 {
            s.spawn(move || {
                for tone in [part, part + 3, part + 6] {
                    let mut seed = hash(&[b"tone", &[tone]]);
                    seed[..8].copy_from_slice(&u64::from(tone).to_le_bytes());
                    let score = opus::similarity(&opus::encode(&seed).unwrap(), &seed).unwrap();
                    assert!(score > opus::SIMILAR, "tone {tone}: {score}");
                }
            });
        }
    });
}

#[test]
fn damaged_audio_never_panics() {
    let seed = PLAIN.header.seed;
    let mut at = 1usize;
    for round in 0..60 {
        at = at
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        // Headers first, then the opening frames.
        let reach = if round < 30 { 120 } else { 40_000 };
        for (audio, is_flac) in [(&*FLAC, true), (&*OPUS, false)] {
            let mut bad = audio[..60_000].to_vec();
            bad[(at >> 20) % reach] ^= 1 << (at >> 60);
            // Cut short as well, so even a harmless flip has to be refused.
            assert!(if is_flac {
                flac::verify(&bad, &seed).is_err()
            } else {
                opus::similarity(&bad, &seed).is_err()
            });
        }
    }
}
