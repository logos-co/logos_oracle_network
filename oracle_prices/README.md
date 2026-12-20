# oracle_prices

LEZ actor program storing the oracle price feeds pushed by the LON indexers. Scaffolded with
`spel init` (spel v0.8.1, LEZ v0.4.1).

| path | contents |
| --- | --- |
| `oracle_prices_core/` | the `Message` enum, the `OraclePricesState` type and the feed logic (`FeedState`: dispute window, finalization), shared by the program and clients |
| `oracle_prices_program/` | the handler: one message for one actor, plus actor address helpers |
| `guest/` | the zkVM binary that runs the handler |
| `spel.toml` | the program's IDL, binary, core crate and (after deploying) address |

The Rust client is `../oracle_prices_client` (hand-written: spel v0.8 has no client generator).

## Actors

- **registry**: public PDA of the program, seed `b"oracle_prices"` (zero-padded): the list of feeds.
  - `initialize`: creates it (once).
  - `initialize-feed --feed-id <ID>`: records the feed and creates its PDA (sync message with the PDA seed).
- **feed**: public PDA of the program, seed `feed_id`: a `FeedState` (pending and last final attestation).
  - `submit-attestation ...`: stores a PENDING attestation (finalizes the previous one if its dispute window is over).
  - `finalize-attestation --feed-id <ID> --round <N>`: finalizes the pending one once its dispute window is over.

Submitting and finalizing read the block id from the LEZ clock: the feed stores the operation
(`in_flight`), sends `ReadBlockId` to the clock actor and applies the operation on the reply, in
the same transaction. Declare the clock actor in the access list.

## Build, generate the IDL, deploy

```bash
make test                       # host unit tests (core + handler)
make build                      # guest binary; needs the risc0 toolchain (rzup) and Docker
make idl                        # spel generate-idl (markers in oracle_prices_core)
./deploy.sh <FEE_PAYER> [FEED_ID_HEX...]   # spel deploy + initialize (via the client)
```

`spel deploy` prints the program's address and records it in `spel.toml`. The registry must be
initialized through the client (`cargo run --example initialize` in `../oracle_prices_client`):
`spel send` can't target a fresh PDA root.

## Send and inspect

```bash
spel inspect <REGISTRY_PDA>@oracle_prices
spel send --root <FEED_PDA> --actor <CLOCK_ACCOUNT>@<CLOCK_PROGRAM> -- finalize-attestation --feed-id <ID> --round 42
```

## Changing the program

- Messages and state are Borsh: add new message variants at the end, never reorder or edit
  existing ones, since a variant's position is its tag.
- After a change, `make build idl`, then `spel upgrade --fee-payer <account>`: the new code
  goes to the address in `spel.toml`, and the state stays.
