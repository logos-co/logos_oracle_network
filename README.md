# Logos Oracle Network (LON)

LON is an oracle network providing price feeds to the [Logos Execution Zone (LEZ)](https://github.com/logos-blockchain/logos-execution-zone).

Oracle node **sequencers** register (and stake LON tokens) in the `oracle_register` contract, fetch prices from several
providers (Binance, Coinbase, Uniswap...), sign them and inscribe them in their own zone channel on the Logos blockchain
(using the [zone SDK](https://docs.logos.co/blockchain/zone-sdk/inscribe-data-on-chain-using-zone-sdk)).
**Indexers** read the channels of registered sequencers, verify and aggregate the price observations, then submit
attestations to the `oracle_prices` contract. An attested price is finalized once its dispute window is over, and can
then be used by other LEZ contracts (e.g. `swap_demo`).

## Specification

* RFC: [Logos Oracle Zone](https://github.com/logos-co/logos-lips/blob/master/docs/anoncomms/raw/logos-oracle-zone.md)
* Testing scenarios (not implemented): [Notion](https://app.notion.com/p/Logos-Oracle-File-3658f96fb65c805b8b31ed4e781a9e1c)

## Architecture

```mermaid
flowchart LR
    providers["Price providers<br/>(Binance, Coinbase, Uniswap...)"]

    subgraph node["Oracle node (off-chain)"]
        sequencer["Sequencer"]
        indexer["Indexer"]
    end

    subgraph logos["Logos blockchain"]
        channel["Zone channel<br/>(signed price observations)"]
    end

    subgraph lez["LEZ"]
        register["oracle_register"]
        token["token program<br/>(LON token)"]
        prices["oracle_prices"]
        swap["swap_demo"]
    end

    providers -- prices --> sequencer
    sequencer -- "register + stake" --> register
    register -- "stake transfer" --> token
    sequencer -- inscribe --> channel
    indexer -- "discover sequencers" --> register
    channel -- read --> indexer
    indexer -- "submit / finalize attestation" --> prices
    swap -- "read price" --> prices
```

### Repository layout

| Path | Description |
|------|-------------|
| [`oracle_node/`](oracle_node) | Rust workspace for the off-chain oracle node |
| `oracle_node/sequencer` | Fetches & signs prices, inscribes them in a zone channel, registers in `oracle_register` |
| `oracle_node/indexer` | Reads sequencer channels, aggregates prices, submits attestations to `oracle_prices` |
| `oracle_node/common` | Code shared between sequencer & indexer |
| [`oracle_register/`](oracle_register) | LEZ contract: oracle node registration & staking |
| [`oracle_prices/`](oracle_prices) | LEZ contract: price feeds (attestations, dispute window, finalization) |
| [`swap_demo/`](swap_demo) | Demo LEZ contract using the prices |
| `oracle_register_client/`, `oracle_prices_client/` | Rust clients (hand-written, LEZ v0.4.1) + examples + e2e tests |

## Development

### Prerequisites

* Base: Ubuntu 24.04 + [rustup](https://rustup.rs) + docker
* System packages: `sudo apt install unzip python3.12-dev pkgconf libpcsclite-dev protobuf-compiler`
* [RISC0 toolchain](https://dev.risczero.com/api/zkvm/install) 3.1 (LEZ v0.4.1 uses risc0-zkvm 3.1): `rzup install r0vm <3.1.x>` and `rzup install cargo-risczero <3.1.x>`
* [spel](https://github.com/logos-co/spel) (v0.8.1):
  ```bash
  git clone https://github.com/logos-co/spel.git && cd spel && git checkout v0.8.1
  cargo build -p spel-cli
  ```
* [Logos Execution Zone](https://github.com/logos-blockchain/logos-execution-zone) (v0.4.1, the version used by spel v0.8.1):
  ```bash
  git clone https://github.com/logos-blockchain/logos-execution-zone.git && cd logos-execution-zone && git checkout v0.4.1
  cargo build --release --features standalone -p sequencer_service && cargo build --release -p wallet
  ```
* The LEZ token program (oracle_register stakes LON tokens): [lez-programs](https://github.com/logos-blockchain/lez-programs),
  branch `refactor/lez-v0.4.x` (see [oracle_register README](oracle_register/README.md#token-program))
* Add the binaries to your `$PATH` (e.g. in `~/.bashrc`):
  ```bash
  export PATH="$PATH:$HOME/.risc0/bin:<LEZ_REPO>/target/release:<SPEL_REPO>/target/debug"
  ```
* Check the setup: `wallet --version` && `spel --version`
* Clone this repo with its submodules:
  ```bash
  git clone <LON_REPO_URL> && cd logos_oracle_network
  git submodule update --init --recursive
  ```
  * If the submodule update fails: `cd oracle_node/logos-blockchain && git rm --cached .claude/worktrees/wf_d6259406-6a4-9`

Tip: build artifacts are large, a shared target dir outside the repo can be used: `export CARGO_TARGET_DIR=<SOME_DIR>/<CRATE_NAME>`.

### Run a local LEZ (v0.4.1)

From the `logos-execution-zone` repo, in 2 terminals:
* Terminal 1 (Bedrock node, in docker): `just run-bedrock`
* Terminal 2 (LEZ sequencer, RPC on port 3040): `just run-sequencer`

Notes:
* wait for the sequencer to produce blocks before deploying contracts
* fresh restart: stop both, then `just clean` (removes sequencer / indexer rocksdb, bedrock signing key, debug wallet storage & bedrock docker volumes) and run both again

Wallet:
* create a public account: `wallet account new public` (optionally `--label <LABEL>`)
* list accounts: `wallet account list`
* use the local LEZ: in `~/.lee/wallet/wallet_config.json` (or `$LEE_WALLET_HOME_DIR/wallet_config.json`), set
  `sequencer_addr` to `http://127.0.0.1:3040` (it may point to the public testnet)
* get a funded account (fee payer): import a test account funded by the local genesis
  ```bash
  wallet account import public --secret 10a26a9aec7d34b82364eeae45c5294dbb0a764b000b94eeb9b58511dc487c4d
  # Imported public account Public/7VDm7YRPvimbZgCzuFqCGf6RwPsTV3XY5W9DzT71oain
  wallet account get --account-id Public/7VDm7YRPvimbZgCzuFqCGf6RwPsTV3XY5W9DzT71oain
  ```
  * the balance must be > 0; if it is 0, check `sequencer_addr`
  * this secret is public (from the LEZ repo `Justfile`): local chain only
* delete wallet data: `rm -rf ~/.lee`

### Contracts

Each contract folder has its own README with the detailed build, deploy & manual testing steps:
* [oracle_register](oracle_register/README.md) (also covers the LEZ token program setup)
* [oracle_prices](oracle_prices/README.md)
* [swap_demo](swap_demo/README.md)

#### Build & deploy

oracle_register and oracle_prices are spel v0.8.1 actor programs (scaffolded with `spel init`). From a contract folder:
* Unit tests: `make test`
* Build: `make build`
* Generate idl: `make idl`
* Deploy + initialize (requires a running LEZ v0.4.1): `./deploy.sh ...` (see the contract README); `spel deploy`
  records the program address in `spel.toml`

#### Contract clients

spel v0.8 has no client generator for actor programs: the client crates are hand-written (messages and state
from the contract core crates). They provide examples:
* oracle_register: `cd oracle_register_client && cargo run --example initialize -- ...` / `cargo run --example register -- ...`
* oracle_prices: `cd oracle_prices_client && cargo run --example initialize -- ...`

#### Manual testing

Requires a running LEZ v0.4.1. Follow this order:
1. [LEZ token program](oracle_register/README.md#token-program): deploy it and create the LON token
2. [oracle_register](oracle_register/README.md#register-an-oracle-node): deploy & initialize, register an oracle node
3. [oracle_prices](oracle_prices/README.md): deploy & initialize, create a feed, submit & finalize an attestation

#### E2E tests

Tests live in the client crates (`tests/e2e.rs`). They require a running LEZ v0.4.1, the contracts deployed (address
read from `<CONTRACT>/spel.toml`) and a wallet (`LEE_WALLET_HOME_DIR`) with a funded public account (fee payer); the
oracle_register test also needs the token program deployed (see the test file headers).

`ORACLE_PRICES_FEE_PAYER` / `ORACLE_REGISTER_FEE_PAYER`: base58 id (without the `Public/` prefix) of the account paying
the transaction fees, in native LEZ tokens (not LON). Its key must be in the wallet. The contract messages are sent to
PDAs, which can't sign, so the payer must be given explicitly. On a local LEZ, use the account imported in
[Wallet](#run-a-local-lez-v041). In the oracle_register test, it must also be the mint authority of
the test LON token.

```bash
cd oracle_register_client && ORACLE_REGISTER_FEE_PAYER=... ORACLE_REGISTER_TOKEN_PROGRAM=... RUST_LOG=info cargo test --features e2e_lbc --test e2e -- --nocapture
cd oracle_prices_client && ORACLE_PRICES_FEE_PAYER=... RUST_LOG=info cargo test --features e2e_lbc --test e2e -- --nocapture
```

### Swap demo

Demo contract swapping tokens using the prices of `oracle_prices`. It requires the LEZ token program (see
[oracle_register setup](oracle_register/README.md#setup-lez-token-program)).
See [swap_demo/README.md](swap_demo/README.md). Note: it is not yet updated to LEZ v0.2.4.

### Oracle node

Run all Cargo commands from inside `oracle_node/`:
* Build: `cargo build --workspace`
* Test: `cargo test --workspace`
* Lint: `cargo clippy --workspace -- -D warnings`
* Format: `cargo fmt --all`

#### Configuration

Config files are in `oracle_node/resources/`:
* `register_contract_config.toml` (sequencer & indexer): oracle_register contract info (base58 accounts)
  * `oracle_register_program`: program address (printed by `spel deploy`, in `oracle_register/spel.toml`)
  * `oracle_node_funding_account`: a LON holding of the wallet (for staking)
  * `fee_payer`: a funded public account of the wallet
* `prices_contract_config.json` (indexer): `oracle_prices_program` (program address) and `fee_payer` (base58)
* the wallet: `LEE_WALLET_HOME_DIR` (LEZ v0.4.1 wallet)
* `provider_config.json` (sequencer): price providers endpoints & feed ids
* `uniswap_config.toml` (sequencer): Uniswap v4 contracts, tokens & pool parameters


#### Run

Requires a running LEZ with `oracle_register` and `oracle_prices` deployed and initialized.

* Sequencer (at least one `--provider`: `binance`, `coinbase` or `uniswap`, see `--help`):
  ```bash
  RUST_BACKTRACE=1 RUST_LOG="debug,hyper_util=info,rustls=info,h2=info" cargo run -p sequencer -- --data-folder <DATA_FOLDER> --provider binance
  ```
* Indexer:
  ```bash
  RUST_BACKTRACE=1 RUST_LOG="debug,hyper_util=info,rustls=info,h2=info" cargo run -p indexer
  ```

## Resources

* [spel framework](https://github.com/logos-co/spel)
* [Logos Execution Zone](https://github.com/logos-blockchain/logos-execution-zone)
* [LEZ token program docs](https://github.com/logos-blockchain/lez-programs/tree/main/docs/token)
* [lez-multisig demo runbook](https://github.com/logos-co/lez-multisig/blob/main/scripts/DEMO-RUNBOOK.md)
