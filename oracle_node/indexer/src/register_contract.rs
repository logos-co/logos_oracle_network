use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;
use anyhow::{anyhow, Context};
use tracing::{debug, info};
// third-party: lez
use lee_core::account::AccountId;
use oracle_register_client::{OracleRegisterClient, RegisterState, Wallet};
// internal
use tokio::sync::RwLock;
use common::{run_lez, RegisterContractInfo};
use crate::mtree::TreeSnapshot;

pub async fn fetch_oracle_register_state(rc_info: &RegisterContractInfo) -> anyhow::Result<RegisterState> {
    // LEZ calls are not Send - see run_lez doc
    let rc_info = rc_info.clone();
    run_lez(move || async move { fetch_oracle_register_state_(&rc_info).await }).await
}

async fn fetch_oracle_register_state_(rc_info: &RegisterContractInfo) -> anyhow::Result<RegisterState> {

    let wallet = Wallet::from_env().context("Getting wallet accounts from env")?;
    let client = OracleRegisterClient::new(
        &wallet,
        AccountId::new(rc_info.oracle_register_program),
        AccountId::new(rc_info.fee_payer),
    );

    client
        .fetch_register_state()
        .await?
        .ok_or_else(|| anyhow!("oracle_register contract not initialized"))
}

pub async fn merkle_tree_roots_poll(rc_info: &RegisterContractInfo, merkle_tree_roots: Arc<RwLock<VecDeque<TreeSnapshot>>>, max_capacity: usize, poll_interval: Duration) -> anyhow::Result<()> {

    info!("Starting merkle-tree poll...");
    loop {
        let register_state = fetch_oracle_register_state(rc_info).await?;

        let last_root = {
            let lock = merkle_tree_roots.read().await;
            lock.back().map(|snapshot| snapshot.clone())
        };

        if last_root.is_none() || last_root.unwrap().root != register_state.mtree.current_root {

            let mut write_lock = merkle_tree_roots.write().await;

            if write_lock.len() == max_capacity {
                // SPEC/FIXME: need to specify how many roots to keep (or when to reset roots)
                write_lock.pop_front();
                debug!("Removing Merkle tree root from root cache...");
            }

            write_lock.push_back(TreeSnapshot {
                root: register_state.mtree.current_root.clone(),
                total_leaves: register_state.mtree.len(),
            });
            info!("Added new Merkle tree root");
        }

        tokio::time::sleep(poll_interval).await;
    }
    Ok(())
}

