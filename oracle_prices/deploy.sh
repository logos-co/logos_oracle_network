#!/usr/bin/env bash
# Deploy oracle_prices and initialize its registry (needs a running LEZ v0.4.1).
#   ./deploy.sh <FEE_PAYER> [FEED_ID_HEX...]
set -euo pipefail

FEE_PAYER=${1:?usage: ./deploy.sh <FEE_PAYER> [FEED_ID_HEX...]}
shift
SPEL=${SPEL:-spel}

make build
make deploy SPEL="$SPEL" FEE_PAYER="$FEE_PAYER"
ADDRESS=$(sed -n 's/^address *= *"\(.*\)"/\1/p' spel.toml | head -1)

# `spel send` can't reach the fresh registry PDA: initialize through the client.
(cd ../oracle_prices_client && cargo run --example initialize -- "$ADDRESS" "$FEE_PAYER" "$@")
