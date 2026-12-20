use anyhow::Context;
use tracing::debug;
// third-party - LEZ
use lee_core::account::AccountId;
use oracle_prices_client::{OraclePricesClient, Wallet};
// internal
use common::{run_lez, PricesContractInfo};
use crate::indexer::lon::AttestationSubmission;

/// Submit an attestation to the oracle_prices contract (the feed must be initialized)
/// Note: returns once the transaction is sent (not included)
pub async fn submit_attestation(pc_info: &PricesContractInfo, submission: &AttestationSubmission) -> anyhow::Result<()> {
    // LEZ calls are not Send - see run_lez doc
    let (pc_info, submission) = (pc_info.clone(), submission.clone());
    run_lez(move || async move { submit_attestation_(&pc_info, &submission).await }).await
}

async fn submit_attestation_(pc_info: &PricesContractInfo, submission: &AttestationSubmission) -> anyhow::Result<()> {

    let wallet = Wallet::from_env().context("Getting wallet accounts from env")?;
    let client = prices_client(&wallet, pc_info);

    let attestation = oracle_prices_client::AttestationSubmission {
        feed_id: submission.feed_id.as_slice().try_into()?,
        round: submission.round.try_into()?,
        price: submission.price.try_into()?,
        confidence: submission.confidence.try_into()?,
        set_hash: submission.set_hash.as_slice().try_into()?,
        proposer_oracle_id: submission.proposer_oracle_id.as_slice().try_into()?,
        proposer_channel_id: submission.proposer_channel_id.as_slice().try_into()?,
        proposer_leaf_index: submission.proposer_leaf_index,
        proposer_membership_proof: submission.proposer_membership_proof.clone(),
        decimals: submission.decimals,
    };

    let hash = client.submit_attestation(attestation).await?;
    debug!("submit_attestation tx: {}", hash);
    Ok(())
}

/// Finalize the pending attestation (feed_id, round) - dispute window must be over
/// Note: returns once the transaction is sent (not included)
pub async fn finalize_attestation(pc_info: &PricesContractInfo, feed_id: &[u8], round: i64) -> anyhow::Result<()> {
    // LEZ calls are not Send - see run_lez doc
    let (pc_info, feed_id) = (pc_info.clone(), feed_id.to_vec());
    run_lez(move || async move { finalize_attestation_(&pc_info, &feed_id, round).await }).await
}

async fn finalize_attestation_(pc_info: &PricesContractInfo, feed_id: &[u8], round: i64) -> anyhow::Result<()> {

    let wallet = Wallet::from_env().context("Getting wallet accounts from env")?;
    let client = prices_client(&wallet, pc_info);

    let hash = client
        .finalize_attestation(feed_id.try_into()?, round.try_into()?)
        .await?;
    debug!("finalize_attestation tx: {}", hash);
    Ok(())
}

fn prices_client<'w>(wallet: &'w Wallet, pc_info: &PricesContractInfo) -> OraclePricesClient<'w> {
    OraclePricesClient::new(
        wallet,
        AccountId::new(pc_info.oracle_prices_program),
        AccountId::new(pc_info.fee_payer),
    )
}
