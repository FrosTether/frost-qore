//! Write and check test genesis charters and invites. See docs/GENESIS.md.
//! Everything written here is public. Keys stay in password-protected wallets.
use qoin_consensus::invite::{fork_id, Invite};
use qoin_consensus::{parse_hash, SOLFEGGIO};
use qoin_primitives::imprint::{Opening, LOVE_ALWAYS};
use qoin_primitives::genesis::{Charter, FIRST_LINE, PAYOUT_KEYS, PAYOUT_THRESHOLD};
use qoin_wallet::{password, save, unlock};
use std::{env, fs, io::Read, path::Path};
type R<T> = Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "qoin-genesis
  imprint tone HZ OPENING_OUT
  imprint bioscan OPENING_OUT < PACKED_MORPH_HEX
  check-imprint LEAF OPENING
  charter OUT NAME HZ NOT_BEFORE IMPRINT THRESHOLD [INVITE_ADDRESS...] [--payout THREE_ADDRESSES]
  show CHARTER
  fork CHARTER HEIGHT LAST_OPEN_BLOCK
  invite FORK MEMBER HZ EXPIRES_HEIGHT OUT
  sign FORK INVITE WALLET OUT
  check CHARTER FORK INVITE HEIGHT";

fn show(raw: &[u8]) -> R<()> {
    let c = Charter::parse(raw)?;
    println!("network={}", hex::encode(c.network));
    println!("name={} tone={}Hz not-before={} invite={}-of-{}", c.name, c.tone_hz(), c.not_before, c.invite_threshold, c.invite_keys.len());
    println!("imprint={} dedication={LOVE_ALWAYS}", hex::encode(c.imprint));
    if c.payout_keys.is_empty() {
        println!("payout=none: held training and audit coins can never be paid out");
    } else {
        println!("payout={PAYOUT_THRESHOLD}-of-{}", c.payout_keys.len());
    }
    Ok(())
}
fn main() -> R<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["imprint", how @ ..] => {
            let mut blind = [0; 32];
            fs::File::open("/dev/urandom")?.read_exact(&mut blind)?;
            let (opening, out) = match how {
                ["tone", hz, out] => (Opening::tone(hz.parse()?, blind)?, out),
                // Read from stdin, so the scan never lands in shell history or the process list.
                ["bioscan", out] => {
                    let mut scan = String::new();
                    std::io::stdin().take(200).read_to_string(&mut scan)?;
                    (Opening::bioscan(&hex::decode(scan.trim())?, blind)?, out)
                }
                _ => return Err("imprint one thing: `tone HZ OUT` or `bioscan OUT`".into()),
            };
            save(Path::new(out), &opening.bytes())?;
            println!("imprint={}", hex::encode(opening.leaf()));
            Ok(())
        }
        ["check-imprint", leaf, opening] => {
            let o = Opening::parse(&fs::read(opening)?)?;
            if o.leaf() != parse_hash(leaf)? {
                return Err("this opening does not belong to that imprint".into());
            }
            match SOLFEGGIO.iter().find(|hz| o.is_tone(u64::from(**hz))) {
                Some(hz) => println!("tone {hz}Hz"),
                None if o.is_bioscan() => println!("bioscan"),
                None => return Err("quaron imprint: none of the nine tones".into()),
            }
            Ok(())
        }
        ["charter", out, name, hz, not_before, imprint, threshold, keys @ ..] => {
            let at = keys.iter().position(|k| *k == "--payout");
            let (invite, payout) = at.map_or((keys, &[][..]), |i| (&keys[..i], &keys[i + 1..]));
            if at.is_some() && payout.len() != PAYOUT_KEYS {
                return Err("--payout takes three addresses".into());
            }
            let mut text = format!("{FIRST_LINE}\nname={name}\ntone={hz}\nnot-before={not_before}\ndedication={LOVE_ALWAYS}\nimprint={imprint}\ninvite-threshold={threshold}\n");
            for (label, keys) in [("invite-key", invite), ("payout-key", payout)] {
                let mut keys: Vec<_> = keys.iter().map(|k| parse_hash(k)).collect::<Result<_, _>>()?;
                keys.sort_unstable();
                for key in keys {
                    text += &format!("{label}={}\n", hex::encode(key));
                }
            }
            Charter::parse(text.as_bytes())?;
            save(Path::new(out), text.as_bytes())?;
            show(text.as_bytes())
        }
        ["show", charter] => show(&fs::read(charter)?),
        ["fork", charter, height, block] => {
            let c = Charter::parse(&fs::read(charter)?)?;
            println!("{}", hex::encode(fork_id(&c, height.parse()?, &parse_hash(block)?)));
            Ok(())
        }
        ["invite", fork, member, hz, expires, out] => {
            let tone = SOLFEGGIO.iter().position(|t| t.to_string() == *hz).ok_or("pick one of the nine solfeggio tones in Hz")? as u8;
            let fork = parse_hash(fork)?;
            let invite = Invite::generate(&fork, parse_hash(member)?, tone, expires.parse()?)?;
            save(Path::new(out), &invite.bytes())?;
            println!("unsigned invite, wave_seed={}", hex::encode(invite.seed(&fork)));
            Ok(())
        }
        ["sign", fork, src, wallet, out] => {
            let mut invite = Invite::parse(&fs::read(src)?)?;
            invite.add_signature(&parse_hash(fork)?, &unlock(Path::new(wallet), password()?.as_bytes())?)?;
            save(Path::new(out), &invite.bytes())?;
            println!("signatures={}", invite.signatures.len());
            Ok(())
        }
        ["check", charter, fork, src, height] => {
            let (c, fork) = (Charter::parse(&fs::read(charter)?)?, parse_hash(fork)?);
            let invite = Invite::parse(&fs::read(src)?)?;
            invite.verify(&c, &fork, height.parse()?)?;
            println!("invited {} tone={}Hz until height {}", hex::encode(invite.member), SOLFEGGIO[usize::from(invite.tone(&fork))], invite.expires);
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}
