# swap_demo

Demo LEZ contract swapping tokens using the price feeds of the `oracle_prices` contract.

> **Note:** this contract is not yet updated to LEZ v0.2.4, the steps below may be outdated.

Built with the [spel framework](https://github.com/logos-co/spel), see the [root README](../README.md) for the
prerequisites and how to run a local LEZ.

## Build

* Build the guest binary: `make build`
* Generate the idl: `spel generate-idl methods/guest/src/bin/swap_demo.rs > swap_demo-idl.json`

### Build (experimental)

With a target dir outside the repo: `export CARGO_TARGET_DIR=<TARGET_DIR>/swap_demo`, then:

* Docker build: `make build`, then copy the binary where `make deploy` expects it:
  * `cp -v $CARGO_TARGET_DIR/riscv32im-risc0-zkvm-elf/docker/swap_demo.bin methods/guest/target/riscv32im-risc0-zkvm-elf/docker/swap_demo.bin`
* Faster dev build (no docker): `RISC0_USE_DOCKER=0 cargo build -j 8 --release`, then:
  * `cp -v $CARGO_TARGET_DIR/riscv-guest/swap_demo-methods/swap_demo-guest/riscv32im-risc0-zkvm-elf/release/swap_demo.bin methods/guest/target/riscv32im-risc0-zkvm-elf/docker/swap_demo.bin`
* Full rebuild: `cargo clean && rm -rf methods/guest/target/ && docker builder prune -f && make build`

## Deploy

Requires a running LEZ and the LEZ token program deployed with a token created
(see [oracle_register setup](../oracle_register/README.md#setup-lez-token-program)).

* `make deploy`

## Manual testing

* Initialize: `spel initialize --token-program-id <TOKEN_PROGRAM_ID_DECIMAL>`
  * the token program id can be computed from its hex form: `cd ../oracle_node && cargo run -p common --example print_program_id -- <PROGRAM_ID_HEX>`
  * TODO: find a better place for this helper
* Initialize a pool:
  * compute the pool PDA & its seed: `cargo run -p pda_seed_tool -- <TOKEN_DEF_ACCOUNT>`
  * `spel initialize-pool --token-definition-account <TOKEN_DEF_ACCOUNT> --pool-pda-seed <POOL_PDA_SEED_HEX> --pool-account <POOL_ACCOUNT>`
* Swap:
  * `spel swap --amount 10 --to <RECIPIENT_ACCOUNT> ...` (see `spel swap --help` for the other arguments)
