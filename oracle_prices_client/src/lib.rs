//! Client for the oracle_prices actor program (LEZ v0.4.1).
//!
//! Hand-written: spel v0.8 has no client generator for actor programs yet. Messages and state
//! types come from `oracle_prices_core`, actor addresses from `oracle_prices_program`.

use std::{collections::BTreeSet, time::Duration};

use anyhow::{Context as _, anyhow, bail};
use common::HashType;
use lee_core::{account::AccountId, program::PdaSeed};
use oracle_prices_core::{FeedState, Message, OraclePricesState, REGISTRY_SEED, feed_seed};
use wallet::{AccountIdentity, AccountMention, WalletCore};

pub use oracle_prices_program::{feed_account_id, feed_actor, registry_account_id, registry_actor};

/// The wallet type the client sends with.
pub type Wallet = WalletCore<sequencer_service_rpc::SequencerClient>;

/// An attestation as submitted by an indexer (see `Message::SubmitAttestation`).
#[derive(Debug, Clone, Default)]
pub struct AttestationSubmission {
    pub feed_id: [u8; 32],
    pub round: u64,
    pub price: u64,
    pub confidence: u64,
    pub set_hash: [u8; 32],
    pub proposer_oracle_id: [u8; 32],
    pub proposer_channel_id: [u8; 32],
    pub proposer_leaf_index: u64,
    pub proposer_membership_proof: Vec<u8>,
    pub decimals: u32,
}

pub struct OraclePricesClient<'w> {
    pub wallet: &'w Wallet,
    /// The program's address (its header account, printed by `spel deploy`).
    pub program: AccountId,
    /// A funded public account of the wallet: the program's actors are PDAs and can't pay.
    pub fee_payer: AccountId,
}

impl<'w> OraclePricesClient<'w> {
    pub fn new(wallet: &'w Wallet, program: AccountId, fee_payer: AccountId) -> Self {
        Self {
            wallet,
            program,
            fee_payer,
        }
    }

    /// Create the registry (once per deployment).
    pub async fn initialize(&self) -> anyhow::Result<HashType> {
        self.send(vec![self.registry_pda()], &Message::Initialize)
            .await
    }

    /// Initialize a price feed: the registry records it and creates the feed PDA.
    pub async fn initialize_feed(&self, feed_id: [u8; 32]) -> anyhow::Result<HashType> {
        self.send(
            vec![self.registry_pda(), self.feed_pda(&feed_id)],
            &Message::InitializeFeed { feed_id },
        )
        .await
    }

    /// Submit an attestation to an initialized feed (stored as PENDING).
    pub async fn submit_attestation(
        &self,
        submission: AttestationSubmission,
    ) -> anyhow::Result<HashType> {
        let feed_id = submission.feed_id;
        let message = Message::SubmitAttestation {
            feed_id,
            round: submission.round,
            price: submission.price,
            confidence: submission.confidence,
            set_hash: submission.set_hash,
            proposer_oracle_id: submission.proposer_oracle_id,
            proposer_channel_id: submission.proposer_channel_id,
            proposer_leaf_index: submission.proposer_leaf_index,
            proposer_membership_proof: submission.proposer_membership_proof,
            decimals: submission.decimals,
        };
        self.send(vec![self.feed_pda(&feed_id), clock_mention()], &message)
            .await
    }

    /// Finalize the pending attestation of `round` (its dispute window must be over).
    pub async fn finalize_attestation(
        &self,
        feed_id: [u8; 32],
        round: u64,
    ) -> anyhow::Result<HashType> {
        self.send(
            vec![self.feed_pda(&feed_id), clock_mention()],
            &Message::FinalizeAttestation { feed_id, round },
        )
        .await
    }

    /// The initialized feeds, or `None` before `initialize`.
    pub async fn fetch_registry(&self) -> anyhow::Result<Option<Vec<[u8; 32]>>> {
        match self.fetch_state(registry_account_id(&self.program)).await? {
            None => Ok(None),
            Some(OraclePricesState::Registry { feeds }) => Ok(Some(feeds)),
            Some(other) => bail!("registry PDA holds a non-registry state: {other:?}"),
        }
    }

    /// The state of feed `feed_id`, or `None` before `initialize_feed`.
    pub async fn fetch_feed_state(&self, feed_id: &[u8; 32]) -> anyhow::Result<Option<FeedState>> {
        match self
            .fetch_state(feed_account_id(&self.program, feed_id))
            .await?
        {
            None => Ok(None),
            Some(OraclePricesState::Feed(feed)) => Ok(Some(feed)),
            Some(other) => bail!("feed PDA holds a non-feed state: {other:?}"),
        }
    }

    /// Wait until `hash` is included; error if it reverted. Returns its block id.
    pub async fn wait_for_tx(&self, hash: HashType) -> anyhow::Result<u64> {
        let (_, block_id) = self
            .wallet
            .poll_transaction(hash)
            .await
            .with_context(|| format!("{hash} was not included"))?;
        let block = self
            .wallet
            .get_block(block_id)
            .await?
            .ok_or_else(|| anyhow!("block {block_id} not found"))?;
        let receipt = block
            .body
            .transactions
            .iter()
            .position(|tx| tx.hash() == hash)
            .and_then(|position| block.body.receipts.get(position).copied())
            .ok_or_else(|| anyhow!("no receipt for {hash} in block {block_id}"))?;
        if !receipt.success {
            bail!("{hash} reverted in block {block_id}");
        }
        Ok(block_id)
    }

    /// The last block id of the chain.
    pub async fn last_block_id(&self) -> anyhow::Result<u64> {
        self.wallet.get_last_block_id().await
    }

    /// Wait until the chain reaches `block_id`.
    pub async fn wait_for_block(&self, block_id: u64) -> anyhow::Result<()> {
        while self.last_block_id().await? < block_id {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        Ok(())
    }

    async fn fetch_state(
        &self,
        account_id: AccountId,
    ) -> anyhow::Result<Option<OraclePricesState>> {
        let actor = lee_core::account::Actor::new(account_id, self.program);
        let Some(account) = self.wallet.get_account_view(actor).await? else {
            return Ok(None);
        };
        let bytes = account.data.actor_state(self.program);
        if bytes.is_empty() {
            return Ok(None);
        }
        Ok(Some(
            borsh::from_slice(bytes).context("decoding oracle_prices state")?,
        ))
    }

    /// Send `message` to the first of `accounts` (the root) in a public transaction.
    async fn send(
        &self,
        accounts: Vec<AccountMention>,
        message: &Message,
    ) -> anyhow::Result<HashType> {
        let bytes = borsh::to_vec(message)?;
        self.wallet
            .send_pub_tx_paid_by(accounts, 0, bytes, Some(self.fee_payer))
            .await
            .map_err(|e| anyhow!("send refused by the wallet: {e:#}"))
    }

    /// A PDA of the program, named by its seed: the wallet adds the admission evidence a fresh
    /// one needs.
    fn pda(&self, seed: [u8; 32]) -> AccountMention {
        mention(
            AccountIdentity::PublicPda {
                program: self.program,
                seed: PdaSeed::new(seed),
            },
            self.program,
        )
    }

    fn registry_pda(&self) -> AccountMention {
        self.pda(REGISTRY_SEED)
    }

    fn feed_pda(&self, feed_id: &[u8; 32]) -> AccountMention {
        self.pda(feed_seed(feed_id))
    }
}

/// The clock actor, read (never authorized) by the feeds.
fn clock_mention() -> AccountMention {
    let clock = clock_core::clock_actor();
    mention(
        AccountIdentity::PublicNoSign(clock.account_id),
        clock.program_account_id,
    )
}

fn mention(identity: AccountIdentity, program: AccountId) -> AccountMention {
    AccountMention {
        identity,
        program_account_id: program,
        authorizes: false,
        address_openings: BTreeSet::new(),
    }
}
