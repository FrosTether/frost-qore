//! Whole-network tests over real loopback UDP, with real RandomX.
use frozen_opus::{
    ai::{self, Brain, Worker},
    hash,
    ledger::{LockInfo, Out, ATOMS, MATURITY},
    link::Endpoint,
    node::{Client, Node},
    random,
    seal::Identity,
    wallet::Wallet,
    Hash,
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

fn node(worker: Option<Worker>, peers: &[&Arc<Node>]) -> Arc<Node> {
    let (ep, ev) = Endpoint::open("127.0.0.1:0", Identity::generate(), true).unwrap();
    Node::start(
        ep,
        ev,
        None,
        worker,
        peers.iter().map(|p| addr(p)).collect(),
    )
    .unwrap()
}
fn addr(n: &Arc<Node>) -> String {
    format!("{}#{}", n.endpoint.addr(), hex::encode(n.endpoint.pin()))
}
fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(120);
    while !ok() {
        assert!(Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}
fn info(c: &Client, w: &Wallet) -> Vec<LockInfo> {
    c.locks(&w.locks()).unwrap().2
}

/// asker -> relay -> AI node, with a separate miner: a paid, private prompt.
#[test]
fn paid_private_prompt_across_nodes() {
    let dir = std::env::temp_dir().join(format!("frozen-opus-net-{}", hex::encode(random::<6>())));
    std::fs::create_dir(&dir).unwrap();
    let (mut w, _) = Wallet::create(&dir.join("w.fz"), "long enough", None).unwrap();
    let coinbase = w.address().unwrap();
    let pay_to: Hash = hash(&[b"worker payout"]);
    let signer = qoin_crypto::create(qoin_crypto::ML).unwrap();

    let relay = node(None, &[]);
    let brain = node(
        Some(Worker::new(
            Brain::Echo,
            "echo".into(),
            ATOMS,
            pay_to,
            signer,
        )),
        &[&relay],
    );
    let miner = node(None, &[&relay]);
    miner.mine(coinbase);
    until("blocks reach the AI node", || {
        brain.status().0 > MATURITY + 1
    });

    // A node that joins late catches up.
    let late = node(None, &[&brain]);
    until("late node syncs", || {
        late.status().0 + 1 >= brain.status().0 && late.status().0 > MATURITY
    });

    let c = Client::connect(&addr(&relay)).unwrap();
    until("the offer reaches the relay", || {
        c.offers().unwrap().len() == 1
    });
    let offer = c.offers().unwrap().remove(0);

    // Underpaying is refused before any work, and nothing is spent.
    let free = ai::ask(&offer, "hello", None).unwrap();
    assert!(c.ask(offer.worker(), &free).unwrap_err().contains("price"));

    let s = frozen_opus::scrub::scrub("My name is Dana Whitfield. Say hi.", &[], &[]);
    let tx = w
        .pay(
            &info(&c, &w),
            vec![Out {
                lock: offer.pay_to,
                atoms: offer.price,
            }],
        )
        .unwrap();
    let job = ai::ask(&offer, &s.text, Some(tx.clone())).unwrap();
    let raw = c.ask(offer.worker(), &job).unwrap();
    assert!(
        !raw.contains("Dana") && !raw.contains("Whitfield"),
        "the AI node saw a stand-in"
    );
    assert_eq!(
        s.restore(&raw),
        "You said: My name is Dana Whitfield. Say hi."
    );

    // One payment buys one answer.
    let again = ai::ask(&offer, "more", Some(tx.clone())).unwrap();
    assert!(c.ask(offer.worker(), &again).is_err());

    until("the payment is mined", || {
        c.locks(&[pay_to]).unwrap().2[0].atoms == ATOMS
    });
    let gone = &c.locks(&tx.body.from).unwrap().2[0];
    assert!(gone.retired);
    // The miner still pays the retired lock; new rewards follow it to the live one.
    until("rewards follow the retired lock", || {
        info(&c, &w).iter().any(|i| i.immature > 0)
    });

    for n in [relay, brain, miner, late] {
        n.stop();
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Two groups mine apart, then meet and agree.
#[test]
fn split_network_heals() {
    let a = node(None, &[]);
    let b = node(None, &[]);
    a.mine([1; 32]);
    b.mine([2; 32]);
    until("both mine", || a.status().0 > 3 && b.status().0 > 3);
    assert_ne!(a.status().1, b.status().1);
    let bridge = node(None, &[&a, &b]);
    until("one chain", || {
        let (x, y, z) = (a.status(), b.status(), bridge.status());
        x.0 > 6 && x.1 == y.1 && y.1 == z.1
    });
    for n in [a, b, bridge] {
        n.stop();
    }
}
