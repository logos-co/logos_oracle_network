//! Register an oracle node (and stake `LON_STAKE_AMOUNT` LON) to a deployed oracle_register.
//!
//! Usage (wallet from `LEE_WALLET_HOME_DIR`, as for spel):
//!   cargo run --example register -- <PROGRAM_ADDRESS> <FEE_PAYER> <ORACLE_KEY_HEX> <FUNDING_HOLDING>
//!
//! `FUNDING_HOLDING` is a LON holding of the wallet (it signs), the stake comes from it.

use std::str::FromStr as _;

use anyhow::{Context as _, anyhow};
use lee_core::account::AccountId;
use oracle_register_client::{OracleRegisterClient, Wallet, vault_account_id};

const USAGE: &str =
    "usage: register <PROGRAM_ADDRESS> <FEE_PAYER> <ORACLE_KEY_HEX> <FUNDING_HOLDING>";

fn account_arg(raw: Option<String>) -> anyhow::Result<AccountId> {
    let raw = raw.context(USAGE)?;
    AccountId::from_str(&raw).map_err(|e| anyhow!("{raw}: {e:?}"))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let program = account_arg(args.next())?;
    let fee_payer = account_arg(args.next())?;
    let key_hex = args.next().context(USAGE)?;
    let oracle_key: [u8; 32] = hex::decode(&key_hex)?
        .try_into()
        .map_err(|_| anyhow!("{key_hex}: an oracle key is 32 bytes"))?;
    let funding_holding = account_arg(args.next())?;

    let wallet = Wallet::from_env().context("opening the wallet (LEE_WALLET_HOME_DIR)")?;
    let client = OracleRegisterClient::new(&wallet, program, fee_payer);

    let hash = client.register(oracle_key, funding_holding).await?;
    let block = client.wait_for_tx(hash).await?;
    println!(
        "oracle {key_hex} registered (tx {hash}, block {block}), vault: {}",
        vault_account_id(&program, &oracle_key)
    );
    Ok(())
}
