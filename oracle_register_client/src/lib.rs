//! Client for the oracle_register actor program (LEZ v0.4.1).
//!
//! Hand-written: spel v0.8 has no client generator for actor programs yet. Messages and state
//! types come from `oracle_register_core`, actor addresses from `oracle_register_program`.

use std::collections::BTreeSet;

use anyhow::{Context as _, anyhow, bail};
use common::HashType;
use lee_core::{
    account::{AccountId, Actor},
    program::PdaSeed,
};
use oracle_register_core::{Message, REGISTRY_SEED, vault_seed};
use token_core::{TokenDefinition, TokenHolding, TokenState};
use wallet::{AccountIdentity, AccountMention, WalletCore};

pub use oracle_register_core::{LON_STAKE_AMOUNT, RegisterState};
pub use oracle_register_program::{registry_account_id, registry_actor, vault_account_id};

/// The wallet type the client sends with.
pub type Wallet = WalletCore<sequencer_service_rpc::SequencerClient>;

pub struct OracleRegisterClient<'w> {
    pub wallet: &'w Wallet,
    /// The program's address (its header account, printed by `spel deploy`).
    pub program: AccountId,
    /// A funded public account of the wallet, paying the fees.
    pub fee_payer: AccountId,
}

impl<'w> OracleRegisterClient<'w> {
    pub fn new(wallet: &'w Wallet, program: AccountId, fee_payer: AccountId) -> Self {
        Self {
            wallet,
            program,
            fee_payer,
        }
    }

    /// Create the registry (once per deployment). `owner` (a public account of the wallet) signs.
    ///
    /// Refused if `lon_definition` is not a token definition of `token_program`: the registry
    /// can't be initialized again, and no oracle could register.
    pub async fn initialize(
        &self,
        owner: AccountId,
        token_program: AccountId,
        lon_definition: AccountId,
    ) -> anyhow::Result<HashType> {
        fetch_token_definition(self.wallet, token_program, lon_definition)
            .await?
            .ok_or_else(|| {
                anyhow!("no token definition at {lon_definition} (token program {token_program})")
            })?;

        self.send(
            vec![self.registry_pda(), signer(owner, self.program)],
            &Message::Initialize {
                owner: *owner.value(),
                token_program: *token_program.value(),
                lon_definition: *lon_definition.value(),
            },
        )
        .await
    }

    /// Register `oracle_key` and stake `LON_STAKE_AMOUNT` LON from `funding_holding` (a LON
    /// holding of the wallet, which signs) into the oracle's vault.
    pub async fn register(
        &self,
        oracle_key: [u8; 32],
        funding_holding: AccountId,
    ) -> anyhow::Result<HashType> {
        let state = self
            .fetch_register_state()
            .await?
            .ok_or_else(|| anyhow!("oracle_register not initialized"))?;
        let token_program = AccountId::new(state.token_program);
        let lon_definition = AccountId::new(state.lon_definition);

        self.send(
            vec![
                self.registry_pda(),
                // Signs: the registry forwards its grant to the token transfer
                signer(funding_holding, token_program),
                // The vault: a holding at the token program, PDA of this program (fresh on the
                // first registration: the wallet adds the admission evidence)
                mention(
                    AccountIdentity::PublicPda {
                        program: self.program,
                        seed: PdaSeed::new(vault_seed(&oracle_key)),
                    },
                    token_program,
                ),
                // The LON definition initializes the vault holding
                mention(AccountIdentity::PublicNoSign(lon_definition), token_program),
            ],
            &Message::Register {
                oracle_key,
                funding_holding: *funding_holding.value(),
            },
        )
        .await
    }

    /// The registry state, or `None` before `initialize`.
    pub async fn fetch_register_state(&self) -> anyhow::Result<Option<RegisterState>> {
        let bytes = self
            .fetch_actor_state(Actor::new(registry_account_id(&self.program), self.program))
            .await?;
        bytes
            .map(|bytes| borsh::from_slice(&bytes).context("decoding oracle_register state"))
            .transpose()
    }

    /// The stake vault of `oracle_key` (a token holding), or `None` if not created.
    pub async fn fetch_vault(
        &self,
        token_program: AccountId,
        oracle_key: &[u8; 32],
    ) -> anyhow::Result<Option<TokenHolding>> {
        fetch_token_holding(
            self.wallet,
            token_program,
            vault_account_id(&self.program, oracle_key),
        )
        .await
    }

    /// Wait until `hash` is included; error if it reverted. Returns its block id.
    pub async fn wait_for_tx(&self, hash: HashType) -> anyhow::Result<u64> {
        wait_for_tx(self.wallet, hash).await
    }

    async fn fetch_actor_state(&self, actor: Actor) -> anyhow::Result<Option<Vec<u8>>> {
        fetch_actor_state(self.wallet, actor).await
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

    /// The registry PDA: the wallet adds the admission evidence a fresh one needs.
    fn registry_pda(&self) -> AccountMention {
        mention(
            AccountIdentity::PublicPda {
                program: self.program,
                seed: PdaSeed::new(REGISTRY_SEED),
            },
            self.program,
        )
    }
}

/// The token holding at `account` (token program `token_program`), or `None` if empty.
pub async fn fetch_token_holding(
    wallet: &Wallet,
    token_program: AccountId,
    account: AccountId,
) -> anyhow::Result<Option<TokenHolding>> {
    match fetch_actor_state(wallet, Actor::new(account, token_program)).await? {
        None => Ok(None),
        Some(bytes) => match borsh::from_slice(&bytes).context("decoding token state")? {
            TokenState::Holding(holding) => Ok(Some(holding)),
            TokenState::Definition(_) => bail!("{account} is a token definition, not a holding"),
        },
    }
}

/// The token definition at `account` (token program `token_program`), or `None` if empty.
pub async fn fetch_token_definition(
    wallet: &Wallet,
    token_program: AccountId,
    account: AccountId,
) -> anyhow::Result<Option<TokenDefinition>> {
    match fetch_actor_state(wallet, Actor::new(account, token_program)).await? {
        None => Ok(None),
        Some(bytes) => match borsh::from_slice(&bytes).context("decoding token state")? {
            TokenState::Definition(definition) => Ok(Some(definition)),
            TokenState::Holding(holding) => bail!(
                "{account} is a token holding, not a definition (its definition: {})",
                holding.definition_id
            ),
        },
    }
}

/// The actor state of `actor`, or `None` if empty.
pub async fn fetch_actor_state(wallet: &Wallet, actor: Actor) -> anyhow::Result<Option<Vec<u8>>> {
    let Some(account) = wallet.get_account_view(actor).await? else {
        return Ok(None);
    };
    let bytes = account.data.actor_state(actor.program_account_id);
    Ok((!bytes.is_empty()).then(|| bytes.to_vec()))
}

/// Wait until `hash` is included; error if it reverted. Returns its block id.
pub async fn wait_for_tx(wallet: &Wallet, hash: HashType) -> anyhow::Result<u64> {
    let (_, block_id) = wallet
        .poll_transaction(hash)
        .await
        .with_context(|| format!("{hash} was not included"))?;
    let block = wallet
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

/// A public account of the wallet, signing, as an actor of `program`.
pub fn signer(account: AccountId, program: AccountId) -> AccountMention {
    AccountMention {
        authorizes: true,
        ..mention(AccountIdentity::Public(account), program)
    }
}

/// An account mention, not authorizing.
pub fn mention(identity: AccountIdentity, program: AccountId) -> AccountMention {
    AccountMention {
        identity,
        program_account_id: program,
        authorizes: false,
        address_openings: BTreeSet::new(),
    }
}
