# oracle_prices

LEZ contract storing the oracle price feeds. Indexers submit price attestations per feed & round; an attestation stays
pending until its dispute window (`DISPUTE_WINDOW_BLOCKS` blocks) is over and is then finalized as the last final price.

Built with the [spel framework](https://github.com/logos-co/spel), see the [root README](../README.md) for the
prerequisites and how to run a local LEZ.

## Build

* Build the guest binary: `make build`
* Generate the idl: `spel generate-idl methods/guest/src/bin/oracle_prices.rs > oracle_prices-idl.json`
* Generate the client code: `spel-client-gen --idl oracle_prices-idl.json --out-dir ../oracle_prices_client/src` (then update `../oracle_prices_client/src/lib.rs` accordingly)

### Build (experimental)

With a target dir outside the repo: `export CARGO_TARGET_DIR=<TARGET_DIR>/oracle_prices`, then:

* Docker build: `make build`, then copy the binary where `make deploy` expects it:
  * `cp -v $CARGO_TARGET_DIR/riscv32im-risc0-zkvm-elf/docker/oracle_prices.bin methods/guest/target/riscv32im-risc0-zkvm-elf/docker/oracle_prices.bin`
* Faster dev build (no docker): `RISC0_USE_DOCKER=0 cargo build -j 8 --release`, then:
  * `cp -v $CARGO_TARGET_DIR/riscv-guest/oracle_prices-methods/oracle_prices-guest/riscv32im-risc0-zkvm-elf/release/oracle_prices.bin methods/guest/target/riscv32im-risc0-zkvm-elf/docker/oracle_prices.bin`
* Full rebuild: `cargo clean && rm -rf methods/guest/target/ && docker builder prune -f && make build`

## Deploy

Requires a running LEZ.

* `make deploy`

## Manual testing

* Initialize: `spel initialize`
* Initialize a feed (feed id: hex64 or string <= 32 chars):
  * `spel initialize-feed --feed-id manual_feed_1`
* Submit an attestation (the price is pending until the dispute window is over):
  * `spel submit-attestation --feed-id manual_feed_1 --round 1 --price 1000 --decimals 8 --confidence 4242 --set-hash <SET_HASH_HEX> --proposer-oracle-id <ORACLE_ID_HEX> --proposer-channel-id <CHANNEL_ID_HEX> --proposer-leaf-index 0 --proposer-membership-proof 0 --clock <CLOCK_ACCOUNT>`
    * `--set-hash`, `--proposer-oracle-id`, `--proposer-channel-id`: 32 bytes hex (e.g. `0303...03`)
    * `--clock`: LEZ clock account (`CLOCK_01_PROGRAM_ACCOUNT_ID`, e.g. `4BdcjoXkq786TMWcBGGHqcxeLYMZmn17rL4eM9ZyRWNU`)
    * `--proposer-membership-proof`: not verified yet by the contract; spel cannot parse an empty `Vec<u8>` (`""`), so pass a dummy `0`
* Finalize the attestation (after `DISPUTE_WINDOW_BLOCKS` blocks, otherwise rejected):
  * `spel finalize-attestation --feed-id manual_feed_1 --round 1 --clock <CLOCK_ACCOUNT>`
* Get the price (`pending` after submit, `last_final` after finalize):
  * `spel pda feed_price --feed-id manual_feed_1` then `spel inspect <FEED_PRICE_PDA> --type FeedState`
* Get the feeds:
  * `spel pda oracle_prices_account` then `spel inspect <ORACLE_PRICES_PDA> --type OraclePricesState`
* Note: `[u8; 32]` fields (feed_id, set_hash...) are displayed by `spel inspect` as account ids (`Public/...`)

## E2E test

Requires a running LEZ (see [root README](../README.md#e2e-tests)):

```bash
cd ../oracle_prices_client && RUST_LOG=info cargo test --features e2e_lbc --test e2e -- --nocapture
```
