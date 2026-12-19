use qoin_primitives::{header::reference_genesis, tape_b::*, Hash};
use std::{env, fs::File, io::BufWriter, io::Write};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = env::args().collect();
    if !(3..=4).contains(&a.len()) {
        return Err("usage: qoin-tape-b genesis|HEX OUTPUT.wav [1|300]".into());
    }
    let id: Hash = if a[1] == "genesis" {
        reference_genesis().block_id()
    } else {
        hex::decode(&a[1])?.try_into().map_err(|_| "block id")?
    };
    let seconds = a.get(3).map_or(Ok(300), |s| s.parse())?;
    wav_header(seconds).ok_or("choose 1 or 300 seconds")?;
    let mut out = BufWriter::new(File::create_new(&a[2])?);
    write_wav(&mut out, &id, seconds)?;
    out.flush()?;
    println!(
        "block={} params={:?} frames={} bytes={}",
        hex::encode(id),
        derive_params(&id),
        seconds * SAMPLE_RATE,
        44 + 4 * seconds * SAMPLE_RATE
    );
    Ok(())
}
