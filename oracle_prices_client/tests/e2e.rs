//! End-to-end test of the oracle_prices program on a running LEZ v0.4.1 sequencer.
//!
//! Setup (manual):
//! - `LEE_WALLET_HOME_DIR` (and `LEE_WALLET_PASSWORD` for an encrypted wallet): the wallet
//!   used to send, as for `spel`;
//! - `ORACLE_PRICES_FEE_PAYER`: a funded public account of that wallet (base58 id);
//! - the program deployed (`cd oracle_prices && make build deploy FEE_PAYER=...`), its address
//!   in `ORACLE_PRICES_PROGRAM`, else read from `oracle_prices/spel.toml`.
//!
//! Run: `RUST_LOG=info cargo test --features e2e_lbc --test e2e -- --nocapture`

use std::str::FromStr as _;

use anyhow::{Context as _, anyhow};
use lee_core::account::AccountId;
use oracle_prices_client::{AttestationSubmission, OraclePricesClient, Wallet};
use oracle_prices_core::{AttestationStatus, DISPUTE_WINDOW_BLOCKS};
use rand::Rng as _;
use serial_test::serial;
use tracing::info;

const SPEL_TOML: &str = "../oracle_prices/spel.toml";

/// Price decimals (same as oracle_node common::PRICE_OBSERVATION_DECIMAL)
const PRICE_DECIMALS: u32 = 6;

fn setup_test_tracing() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_test_writer()
        .try_init();
}

/// The program address: `ORACLE_PRICES_PROGRAM`, else `address` in oracle_prices/spel.toml.
fn program_address() -> anyhow::Result<AccountId> {
    let raw = match std::env::var("ORACLE_PRICES_PROGRAM") {
        Ok(raw) => raw,
        Err(_) => {
            let spel_toml: toml::Table = std::fs::read_to_string(SPEL_TOML)
                .with_context(|| format!("reading {SPEL_TOML}"))?
                .parse()?;
            spel_toml["programs"]["oracle_prices"]
                .get("address")
                .and_then(|a| a.as_str())
                .ok_or_else(|| {
                    anyhow!("no address in {SPEL_TOML}: deploy first or set ORACLE_PRICES_PROGRAM")
                })?
                .to_string()
        }
    };
    AccountId::from_str(&raw).map_err(|e| anyhow!("program address {raw}: {e:?}"))
}

fn fee_payer() -> anyhow::Result<AccountId> {
    let raw = std::env::var("ORACLE_PRICES_FEE_PAYER")
        .context("ORACLE_PRICES_FEE_PAYER: a funded public account of the wallet")?;
    AccountId::from_str(&raw).map_err(|e| anyhow!("fee payer {raw}: {e:?}"))
}

#[tokio::test]
#[serial]
#[cfg_attr(
    not(feature = "e2e_lbc"),
    ignore = "requires a running Logos blockchain (enable feature e2e_lbc)"
)]
async fn test_e2e_oracle_prices() -> anyhow::Result<()> {
    setup_test_tracing();

    let wallet = Wallet::from_env().context("opening the wallet (LEE_WALLET_HOME_DIR)")?;
    let program = program_address()?;
    info!("oracle prices program: {program}");
    let client = OraclePricesClient::new(&wallet, program, fee_payer()?);

    // Initialize (only once, contract state is kept across test runs)
    if client.fetch_registry().await?.is_none() {
        info!("Oracle prices not initialized, doing it now...");
        let hash = client.initialize().await?;
        client.wait_for_tx(hash).await?;
    } else {
        info!("Oracle prices contract already initialized...");
    }
    assert!(client.fetch_registry().await?.is_some());

    // Random feed_id: the contract keeps every initialized feed (test can be run multiple times)
    let feed_id: [u8; 32] = rand::thread_rng().r#gen();
    info!("feed_id: {}", hex::encode(feed_id));
    let hash = client.initialize_feed(feed_id).await?;
    client.wait_for_tx(hash).await?;
    let feeds = client
        .fetch_registry()
        .await?
        .ok_or(anyhow!("no registry"))?;
    assert!(feeds.contains(&feed_id));
    let feed = client
        .fetch_feed_state(&feed_id)
        .await?
        .ok_or(anyhow!("feed not created"))?;
    assert_eq!(feed.feed_id, feed_id);
    assert!(feed.pending.is_none() && feed.last_final.is_none());

    let submission = AttestationSubmission {
        feed_id,
        round: 42,
        price: 3_000_000_000,
        confidence: 1_500,
        set_hash: [3; 32],
        proposer_oracle_id: [1; 32],
        proposer_channel_id: [2; 32],
        proposer_leaf_index: 0,
        proposer_membership_proof: vec![],
        decimals: PRICE_DECIMALS,
    };
    let block_before = client.last_block_id().await?;
    let hash = client.submit_attestation(submission.clone()).await?;
    let block_after = client.wait_for_tx(hash).await?;

    let feed = client
        .fetch_feed_state(&feed_id)
        .await?
        .ok_or(anyhow!("feed disappeared"))?;
    info!("feed state: {feed:?}");
    assert!(feed.in_flight.is_none());
    assert!(feed.last_final.is_none());
    let attested = feed.pending.ok_or(anyhow!("No pending attestation"))?;
    assert_eq!(attested.feed_id, feed_id);
    assert_eq!(attested.price, submission.price);
    assert_eq!(attested.decimals, submission.decimals);
    assert_eq!(attested.round, submission.round);
    assert_eq!(attested.confidence, submission.confidence);
    assert_eq!(attested.status, AttestationStatus::Pending);
    assert_eq!(attested.set_hash, submission.set_hash);
    assert_eq!(attested.proposer_id, submission.proposer_oracle_id);
    // written_at is the block id the feed read from the clock (the previous block's)
    assert!(
        (block_before.saturating_sub(1)..=block_after).contains(&attested.written_at),
        "written_at {} not in [{}, {}]",
        attested.written_at,
        block_before.saturating_sub(1),
        block_after
    );

    // Finalize once the dispute window is over (the clock lags one block behind inclusion)
    // Note: an early finalize is rejected by the program (see oracle_prices_program unit tests)
    info!("Waiting for dispute window to end...");
    client
        .wait_for_block(attested.written_at + DISPUTE_WINDOW_BLOCKS + 1)
        .await?;
    let hash = client
        .finalize_attestation(feed_id, submission.round)
        .await?;
    client.wait_for_tx(hash).await?;

    let feed = client
        .fetch_feed_state(&feed_id)
        .await?
        .ok_or(anyhow!("feed disappeared"))?;
    info!("feed state: {feed:?}");
    assert!(feed.pending.is_none());
    let final_price = feed.last_final.ok_or(anyhow!("No final attestation"))?;
    assert_eq!(final_price.status, AttestationStatus::Final);
    assert_eq!(final_price.round, submission.round);
    assert_eq!(final_price.price, submission.price);
    assert_eq!(final_price.written_at, attested.written_at);

    Ok(())
}
