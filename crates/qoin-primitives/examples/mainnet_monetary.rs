//! Export the compiled monetary policy for scripts/check-mainnet-monetary.py.
use qoin_primitives::monetary::mainnet as m;

fn main() {
    println!(
        concat!(
            "{{\"schema\":1,\"network\":\"qoin-mainnet\",",
            "\"atoms_per_qoin\":{},\"max_supply_atoms\":{},\"premine_atoms\":{},",
            "\"initial_block_subsidy_atoms\":{},\"epoch_blocks\":{},",
            "\"decay_numerator\":{},\"decay_denominator\":{},\"active_epochs\":{},",
            "\"terminal_height\":{},\"terminal_subsidy_atoms\":{},",
            "\"coinbase_maturity_blocks\":{}}}"
        ),
        m::ATOMS_PER_QOIN,
        m::MAX_SUPPLY_ATOMS,
        m::PREMINE_ATOMS,
        m::INITIAL_REWARD_ATOMS,
        m::EPOCH_BLOCKS,
        m::DECAY_NUM,
        m::DECAY_DEN,
        m::ACTIVE_EPOCHS,
        m::TERMINAL_HEIGHT,
        m::TERMINAL_DUST_ATOMS,
        m::COINBASE_MATURITY,
    );
}
