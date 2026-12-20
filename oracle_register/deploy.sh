#!/usr/bin/env bash
# Deploy oracle_register and initialize its registry (needs a running LEZ v0.4.1 and the
# lez-programs token program deployed, with the LON token created).
#   ./deploy.sh <FEE_PAYER> <OWNER> <TOKEN_PROGRAM> <LON_DEFINITION>
set -euo pipefail

USAGE="usage: ./deploy.sh <FEE_PAYER> <OWNER> <TOKEN_PROGRAM> <LON_DEFINITION>"
FEE_PAYER=${1:?$USAGE}
OWNER=${2:?$USAGE}
TOKEN_PROGRAM=${3:?$USAGE}
LON_DEFINITION=${4:?$USAGE}
SPEL=${SPEL:-spel}

make build
make deploy SPEL="$SPEL" FEE_PAYER="$FEE_PAYER"
ADDRESS=$(sed -n 's/^address *= *"\(.*\)"/\1/p' spel.toml | head -1)

# `spel send` can't reach the fresh registry PDA: initialize through the client.
(cd ../oracle_register_client && \
  cargo run --example initialize -- "$ADDRESS" "$FEE_PAYER" "$OWNER" "$TOKEN_PROGRAM" "$LON_DEFINITION")
