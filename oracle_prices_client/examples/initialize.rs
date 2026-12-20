//! Initialize a deployed oracle_prices program (its registry), then optional feeds.
//!
//! `spel send` can't do it: the registry is a fresh PDA, which needs admission evidence.
//!
//! Usage (wallet from `LEE_WALLET_HOME_DIR`, as for spel):
//!   cargo run --example initialize -- <PROGRAM_ADDRESS> <FEE_PAYER> [FEED_ID_HEX...]

use std::str::FromStr as _;

use anyhow::{Context as _, anyhow};
use lee_core::account::AccountId;
use oracle_prices_client::{OraclePricesClient, Wallet};

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let usage = "usage: initialize <PROGRAM_ADDRESS> <FEE_PAYER> [FEED_ID_HEX...]";
    let program = args.next().context(usage)?;
    let fee_payer = args.next().context(usage)?;
    let program = AccountId::from_str(&program).map_err(|e| anyhow!("{program}: {e:?}"))?;
    let fee_payer = AccountId::from_str(&fee_payer).map_err(|e| anyhow!("{fee_payer}: {e:?}"))?;

    let wallet = Wallet::from_env().context("opening the wallet (LEE_WALLET_HOME_DIR)")?;
    let client = OraclePricesClient::new(&wallet, program, fee_payer);

    if client.fetch_registry().await?.is_none() {
        let hash = client.initialize().await?;
        let block = client.wait_for_tx(hash).await?;
        println!("registry initialized (tx {hash}, block {block})");
    } else {
        println!("registry already initialized");
    }

    for feed_hex in args {
        let feed_id: [u8; 32] = hex::decode(&feed_hex)?
            .try_into()
            .map_err(|_| anyhow!("{feed_hex}: a feed id is 32 bytes"))?;
        let hash = client.initialize_feed(feed_id).await?;
        let block = client.wait_for_tx(hash).await?;
        println!("feed {feed_hex} initialized (tx {hash}, block {block})");
    }
    Ok(())
}
