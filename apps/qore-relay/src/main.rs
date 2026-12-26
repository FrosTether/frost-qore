use qore_relay::{node::{now, Client, Node}, pool::{Pool, MAX_BYTES}};
use std::{env, net::TcpListener};

const USAGE: &str = "usage: qore-relay DATA_DIR LISTEN_ADDR [PEER_HOST:PORT ...]\n       qore-relay status HOST:PORT";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, at] if cmd == "status" => {
            let c = Client::connect(at.as_str())?;
            println!("ok, newest message number {}", c.head);
        }
        [dir, listen, peers @ ..] if !dir.starts_with('-') => {
            let node = Node::new(Pool::open(dir, MAX_BYTES, now())?);
            let server = TcpListener::bind(listen)?;
            println!("qore-relay on {}, holding {} messages, {} peers", server.local_addr()?, node.held(), peers.len());
            peers.iter().for_each(|p| node.follow(p.clone()));
            node.serve(server);
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}
