//! Initialize a deployed oracle_register program (its registry).
//!
//! `spel send` can't do it: the registry is a fresh PDA, which needs admission evidence.
//!
//! Usage (wallet from `LEE_WALLET_HOME_DIR`, as for spel):
//!   cargo run --example initialize -- <PROGRAM_ADDRESS> <FEE_PAYER> <OWNER> <TOKEN_PROGRAM> <LON_DEFINITION>
//!
//! `OWNER` is a public account of the wallet (it signs), `TOKEN_PROGRAM` the token program's
//! address and `LON_DEFINITION` the LON token definition account.

use std::str::FromStr as _;

use anyhow::{Context as _, anyhow};
use lee_core::account::AccountId;
use oracle_register_client::{OracleRegisterClient, Wallet};

const USAGE: &str =
    "usage: initialize <PROGRAM_ADDRESS> <FEE_PAYER> <OWNER> <TOKEN_PROGRAM> <LON_DEFINITION>";

fn account_arg(args: &mut impl Iterator<Item = String>) -> anyhow::Result<AccountId> {
    let raw = args.next().context(USAGE)?;
    AccountId::from_str(&raw).map_err(|e| anyhow!("{raw}: {e:?}"))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let program = account_arg(&mut args)?;
    let fee_payer = account_arg(&mut args)?;
    let owner = account_arg(&mut args)?;
    let token_program = account_arg(&mut args)?;
    let lon_definition = account_arg(&mut args)?;

    let wallet = Wallet::from_env().context("opening the wallet (LEE_WALLET_HOME_DIR)")?;
    let client = OracleRegisterClient::new(&wallet, program, fee_payer);

    if client.fetch_register_state().await?.is_none() {
        let hash = client
            .initialize(owner, token_program, lon_definition)
            .await?;
        let block = client.wait_for_tx(hash).await?;
        println!("registry initialized (tx {hash}, block {block})");
    } else {
        println!("registry already initialized");
    }
    Ok(())
}
