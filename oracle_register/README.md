# oracle_register

LEZ actor program handling the registration of oracle node sequencers. Registering stakes
`LON_STAKE_AMOUNT` LON tokens: they move from a LON holding of the oracle node to a vault PDA of
the program, through the LEZ token program. Scaffolded with `spel init` (spel v0.8.1, LEZ v0.4.1).

| path | contents |
| --- | --- |
| `oracle_register_core/` | the `Message` enum, the `RegisterState` type and the oracle merkle tree (`imt.rs`), shared by the program and clients |
| `oracle_register_program/` | the handler: one message for one actor, plus actor address helpers |
| `guest/` | the zkVM binary that runs the handler |
| `spel.toml` | the program's IDL, binary, core crate and (after deploying) address |

The Rust client is `../oracle_register_client` (hand-written: spel v0.8 has no client generator).

## Actors

- **registry**: public PDA of the program, seed `b"oracle_register"` (zero-padded): a
  `RegisterState` (owner, token program, LON definition, merkle tree of the registered oracle
  keys).
  - `initialize`: creates it (once). The owner signs.
  - `register --oracle-key <KEY> --funding-holding <HOLDING>`: adds the key to the merkle tree,
    creates the oracle's vault (seeded `InitializeHolding` to the token program) and moves the
    stake from the funding holding to it (`Transfer`, with the funding holding's grant: it signs).
- **vault** (one per oracle key): public PDA of the program, seed
  `keccak256(b"oracle_register_vault" ‖ oracle_key)`, a LON holding at the token program.

## Token program

The stake uses the lez-programs token program for LEZ v0.4.1: branch `refactor/lez-v0.4.x` of
[lez-programs](https://github.com/logos-blockchain/lez-programs) (`token_core` is pinned to
`1a549ea9`, the revision deployed on the v0.4.1 testnet, see its `DEPLOYMENTS.md`).

On a local LEZ, from the lez-programs folder (`<PAYER>` is a funded account of the wallet, see the
[root README](../README.md#run-a-local-lez-v041)):

```bash
# Build & deploy the token program: prints <TOKEN_PROGRAM>
make build-programs PROGRAMS="token"
spel deploy target/guest/token.bin --fee-payer <PAYER>

# Create the LON token: 2 fresh accounts, the definition and the holding of the initial supply
wallet account new public --label lon_def      # prints <LON_DEFINITION>
wallet account new public --label lon_holder
spel --idl artifacts/token-idl.json --program <TOKEN_PROGRAM> --fee-payer <PAYER> \
  send --root lon_def --signer lon_def --signer lon_holder -- \
  new-definition --name LON --total-supply 21000 --mint-authority <PAYER> --holding lon_holder
```

- `--root`: the account receiving the message, here the one that becomes the LON definition.
- `--signer`: the definition and the holding must both sign.
- `--mint-authority`: without it the supply is fixed. The e2e test mints LON as its fee payer, so
  both must be the same account.
- add `--dry-run` before the `--` to print the transaction without sending it.

The account id of `lon_holder` (not its label) can then be used as `<FUNDING_HOLDING>` to register an
oracle node. The e2e test
(`../oracle_register_client/tests/e2e.rs`) creates a LON token itself when the registry is not
initialized.

## Build, generate the IDL, deploy

```bash
make test                       # host unit tests (core + handler)
make build                      # guest binary; needs the risc0 toolchain (rzup) and Docker
make idl                        # spel generate-idl (markers in oracle_register_core)
./deploy.sh <FEE_PAYER> <OWNER> <TOKEN_PROGRAM> <LON_DEFINITION>   # spel deploy + initialize
```

`spel deploy` prints the program's address and records it in `spel.toml`. The registry must be
initialized through the client (`cargo run --example initialize` in
`../oracle_register_client`): `spel send` can't target a fresh PDA root.

## Register an oracle node

```bash
cd ../oracle_register_client
cargo run --example register -- <PROGRAM_ADDRESS> <FEE_PAYER> <ORACLE_KEY_HEX> <FUNDING_HOLDING>
```

`<FUNDING_HOLDING>` is a LON holding of the wallet with at least `LON_STAKE_AMOUNT` LON. The
oracle_node sequencer does the same at startup (`register_contract_config.toml`).

Inspect: `spel inspect <REGISTRY_PDA>@oracle_register`.

## Changing the program

- Messages and state are Borsh: add new message variants at the end, never reorder or edit
  existing ones, since a variant's position is its tag.
- After a change, `make build idl`, then `spel upgrade --fee-payer <account>`: the new code
  goes to the address in `spel.toml`, and the state stays.
