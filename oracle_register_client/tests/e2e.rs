//! End-to-end test of the oracle_register program on a running LEZ v0.4.1 sequencer.
//!
//! Setup (manual):
//! - `LEE_WALLET_HOME_DIR` (and `LEE_WALLET_PASSWORD` for an encrypted wallet): the wallet
//!   used to send, as for `spel`;
//! - `ORACLE_REGISTER_FEE_PAYER`: a funded public account of that wallet (base58 id). It is also
//!   the mint authority of the LON token (required), and the registry owner if the test
//!   initializes the registry;
//! - the lez-programs token program (branch `refactor/lez-v0.4.x`) deployed, its address in
//!   `ORACLE_REGISTER_TOKEN_PROGRAM`;
//! - the program deployed (`cd oracle_register && make build deploy FEE_PAYER=...`), its address
//!   in `ORACLE_REGISTER_PROGRAM`, else read from `oracle_register/spel.toml`. The test
//!   initializes it if needed (with a new LON token, mintable by the fee payer).
//!
//! Run: `RUST_LOG=info cargo test --features e2e_lbc --test e2e -- --nocapture`

use std::str::FromStr as _;

use anyhow::{Context as _, anyhow, bail};
use common::HashType;
use lee_core::account::AccountId;
use oracle_register_client::{
    LON_STAKE_AMOUNT, OracleRegisterClient, Wallet, fetch_token_holding, mention, signer,
    vault_account_id, wait_for_tx,
};
use rand::Rng as _;
use serial_test::serial;
use tracing::info;
use wallet::{AccountIdentity, AccountMention};

const SPEL_TOML: &str = "../oracle_register/spel.toml";

/// LON minted into the funding holding of each test run
const FUNDING_AMOUNT: u128 = 1_000;

fn setup_test_tracing() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_test_writer()
        .try_init();
}

fn account_from_env(var: &str) -> anyhow::Result<AccountId> {
    let raw = std::env::var(var).with_context(|| format!("{var} is not set"))?;
    AccountId::from_str(&raw).map_err(|e| anyhow!("{var} {raw}: {e:?}"))
}

/// The program address: `ORACLE_REGISTER_PROGRAM`, else `address` in oracle_register/spel.toml.
fn program_address() -> anyhow::Result<AccountId> {
    if std::env::var("ORACLE_REGISTER_PROGRAM").is_ok() {
        return account_from_env("ORACLE_REGISTER_PROGRAM");
    }
    let spel_toml: toml::Table = std::fs::read_to_string(SPEL_TOML)
        .with_context(|| format!("reading {SPEL_TOML}"))?
        .parse()?;
    let raw = spel_toml["programs"]["oracle_register"]
        .get("address")
        .and_then(|a| a.as_str())
        .ok_or_else(|| {
            anyhow!("no address in {SPEL_TOML}: deploy first or set ORACLE_REGISTER_PROGRAM")
        })?;
    AccountId::from_str(raw).map_err(|e| anyhow!("program address {raw}: {e:?}"))
}

#[tokio::test]
#[serial]
#[cfg_attr(
    not(feature = "e2e_lbc"),
    ignore = "requires a running Logos blockchain (enable feature e2e_lbc)"
)]
async fn test_e2e_oracle_register() -> anyhow::Result<()> {
    setup_test_tracing();

    let mut wallet = Wallet::from_env().context("opening the wallet (LEE_WALLET_HOME_DIR)")?;
    let program = program_address()?;
    let fee_payer = account_from_env("ORACLE_REGISTER_FEE_PAYER")?;
    let token_program = account_from_env("ORACLE_REGISTER_TOKEN_PROGRAM")?;
    info!("oracle register program: {program}, token program: {token_program}");

    // Fresh accounts (kept in the wallet): a LON definition & its initial holding (used only if
    // the registry is not initialized yet), and the funding holding of this run
    let (new_lon_definition, _) = wallet.create_new_account_public(None);
    let (new_lon_holding, _) = wallet.create_new_account_public(None);
    let (funding_holding, _) = wallet.create_new_account_public(None);
    wallet.store_persistent_data()?;
    let wallet = &wallet;

    let client = OracleRegisterClient::new(wallet, program, fee_payer);

    // Initialize (only once, contract state is kept across test runs)
    let lon_definition = match client.fetch_register_state().await? {
        Some(state) => {
            info!("Oracle register contract already initialized...");
            if state.token_program != *token_program.value() {
                bail!("registry initialized with another token program");
            }
            AccountId::new(state.lon_definition)
        }
        None => {
            info!("Oracle register not initialized, creating the LON token...");
            let hash = send_token(
                wallet,
                fee_payer,
                vec![
                    signer(new_lon_definition, token_program),
                    signer(new_lon_holding, token_program),
                ],
                &token_core::Message::NewDefinition {
                    name: "LON".to_string(),
                    total_supply: 21_000,
                    mint_authority: Some(fee_payer),
                    holding: new_lon_holding,
                },
            )
            .await?;
            wait_for_tx(wallet, hash).await?;
            info!("LON definition: {new_lon_definition}");

            info!("Initializing oracle register...");
            let hash = client
                .initialize(fee_payer, token_program, new_lon_definition)
                .await?;
            client.wait_for_tx(hash).await?;
            new_lon_definition
        }
    };
    let state = client
        .fetch_register_state()
        .await?
        .ok_or(anyhow!("registry not initialized"))?;
    assert_eq!(state.lon_definition, *lon_definition.value());

    // Funding holding: initialize it, then mint some LON into it (the fee payer is the LON mint
    // authority)
    info!("Funding holding: {funding_holding}");
    let hash = send_token(
        wallet,
        fee_payer,
        vec![
            signer(funding_holding, token_program),
            mention(AccountIdentity::PublicNoSign(lon_definition), token_program),
        ],
        &token_core::Message::InitializeHolding {
            definition: lon_definition,
        },
    )
    .await?;
    wait_for_tx(wallet, hash).await?;
    let hash = send_token(
        wallet,
        fee_payer,
        vec![
            signer(fee_payer, token_program),
            mention(AccountIdentity::PublicNoSign(lon_definition), token_program),
            mention(
                AccountIdentity::PublicNoSign(funding_holding),
                token_program,
            ),
        ],
        &token_core::Message::Mint {
            definition: lon_definition,
            to: funding_holding,
            amount: FUNDING_AMOUNT,
        },
    )
    .await?;
    wait_for_tx(wallet, hash).await?;
    let funding = fetch_token_holding(wallet, token_program, funding_holding)
        .await?
        .ok_or(anyhow!("funding holding not initialized"))?;
    assert_eq!(funding.balance, FUNDING_AMOUNT);

    // Register a random oracle key (the registry keeps every registered key)
    let oracle_key: [u8; 32] = rand::thread_rng().r#gen();
    info!("Registering oracle key {}", hex::encode(oracle_key));
    let registered_before = state.mtree.len();
    let hash = client.register(oracle_key, funding_holding).await?;
    client.wait_for_tx(hash).await?;

    let state = client
        .fetch_register_state()
        .await?
        .ok_or(anyhow!("registry disappeared"))?;
    assert_eq!(state.mtree.len(), registered_before + 1);
    assert_eq!(state.registered_keys().last(), Some(&oracle_key));

    // The stake moved to the vault
    let vault = client
        .fetch_vault(token_program, &oracle_key)
        .await?
        .ok_or_else(|| anyhow!("no vault {}", vault_account_id(&program, &oracle_key)))?;
    info!("vault: {vault:?}");
    assert_eq!(vault.definition_id, lon_definition);
    assert_eq!(vault.balance, LON_STAKE_AMOUNT);
    let funding = fetch_token_holding(wallet, token_program, funding_holding)
        .await?
        .ok_or(anyhow!("funding holding disappeared"))?;
    assert_eq!(funding.balance, FUNDING_AMOUNT - LON_STAKE_AMOUNT);

    // Registering the same key again is refused
    assert!(
        client.register(oracle_key, funding_holding).await.is_err(),
        "registering twice must be refused"
    );

    Ok(())
}

/// Send a token program message to the first of `accounts`.
async fn send_token(
    wallet: &Wallet,
    fee_payer: AccountId,
    accounts: Vec<AccountMention>,
    message: &token_core::Message,
) -> anyhow::Result<HashType> {
    wallet
        .send_pub_tx_paid_by(accounts, 0, borsh::to_vec(message)?, Some(fee_payer))
        .await
        .map_err(|e| anyhow!("token message refused by the wallet: {e:#}"))
}
