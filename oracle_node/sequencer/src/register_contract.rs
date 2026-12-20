use std::sync::Arc;
use std::time::Duration;
// third-party
use anyhow::{anyhow, Context};
use tracing::{info, debug};
use rs_merkle::{MerkleTree, algorithms::Keccak256};
// third-party - LB
use lee_core::account::AccountId;
use oracle_register_client::{OracleRegisterClient, RegisterState, Wallet, vault_account_id};
// internal
use tokio::sync::RwLock;
use common::{run_lez, RegisterContractInfo};

/// Register the oracle node (if not already registered) and return its index in the merkle tree
pub async fn sequencer_register(
    rc_info: RegisterContractInfo,
    node_id: &[u8; 32]
) -> anyhow::Result<u32> {
    // LEZ calls are not Send - see run_lez doc
    let node_id = *node_id;
    run_lez(move || async move { sequencer_register_(rc_info, &node_id).await }).await
}

async fn sequencer_register_(
    rc_info: RegisterContractInfo,
    node_id: &[u8; 32]
) -> anyhow::Result<u32> {

    let wallet = Wallet::from_env().context("Getting wallet accounts from env")?;
    let client = register_client(&wallet, &rc_info);

    debug!("Fetching oracle register state...");
    let register_state = fetch_register_state(&client).await?;

    if !register_state.is_registered(node_id) {
        info!("Oracle node (ID {:?}) not registered", node_id);
        info!(
            "Registering (stake vault: {})...",
            vault_account_id(&client.program, node_id)
        );

        let tx_hash = client
            .register(*node_id, AccountId::new(rc_info.oracle_node_funding_account))
            .await?;
        debug!("Tx hash: {}", tx_hash);

        info!("Waiting for confirmation...");
        let block_id = client.wait_for_tx(tx_hash).await?;
        debug!("Transaction confirmed — included in block {}.", block_id);

        info!("Register success!");
    } else {
        info!("Already registered, nothing to do...");
    }

    info!("Fetching oracle_register to find oracle index...");
    let register_state = fetch_register_state(&client).await?;
    let oracle_node_mtree_index = register_state
        .registered_keys()
        .iter()
        .position(|pk| pk == node_id)
        .ok_or(anyhow!("Could not find oracle node in merkle tree"))?;

    Ok(oracle_node_mtree_index as u32)
}

// TODO / FIXME: duplicated code (see indexer)
pub async fn fetch_oracle_register_state(rc_info: &RegisterContractInfo) -> anyhow::Result<RegisterState> {
    // LEZ calls are not Send - see run_lez doc
    let rc_info = rc_info.clone();
    run_lez(move || async move { fetch_oracle_register_state_(&rc_info).await }).await
}

async fn fetch_oracle_register_state_(rc_info: &RegisterContractInfo) -> anyhow::Result<RegisterState> {
    let wallet = Wallet::from_env().context("Getting wallet accounts from env")?;
    fetch_register_state(&register_client(&wallet, rc_info)).await
}

async fn fetch_register_state(client: &OracleRegisterClient<'_>) -> anyhow::Result<RegisterState> {
    client
        .fetch_register_state()
        .await?
        .ok_or_else(|| anyhow!("oracle_register contract not initialized"))
}

fn register_client<'w>(wallet: &'w Wallet, rc_info: &RegisterContractInfo) -> OracleRegisterClient<'w> {
    OracleRegisterClient::new(
        wallet,
        AccountId::new(rc_info.oracle_register_program),
        AccountId::new(rc_info.fee_payer),
    )
}

pub async fn merkle_tree_poll(rc_info: &RegisterContractInfo, merkle_tree: Arc<RwLock<MerkleTree<Keccak256>>>, poll_interval: Duration) -> anyhow::Result<()> {

    info!("Starting merkle-tree poll...");
    loop {
        let register_state = fetch_oracle_register_state(rc_info).await?;

        let current_root = {
            let lock = merkle_tree.read().await;
            lock.root()
        };

        // Only rebuild if the on-chain root changed (or tree is empty)
        if current_root.is_none() || current_root.unwrap() != register_state.mtree.current_root {
            let leaves: Vec<[u8; 32]> = register_state.registered
                .into_iter()
                .filter(|l| l != &[0u8; 32])
                .collect();

            let new_tree = MerkleTree::from_leaves(&leaves);

            // Update the cache
            let mut write_lock = merkle_tree.write().await;
            *write_lock = new_tree;
            info!("Merkle tree updated with new root!");
        }

        tokio::time::sleep(poll_interval).await;
    }
    Ok(())
}

