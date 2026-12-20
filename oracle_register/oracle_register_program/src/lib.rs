//! The oracle_register program. Each run handles one message for one actor (see
//! `oracle_register_core` for the actors and messages).
//!
//! Registering stakes `LON_STAKE_AMOUNT` LON with the LEZ token program, in the same transaction:
//! the registry initializes the oracle's vault (its PDA, a LON holding at the token program) with
//! a seeded `InitializeHolding`, then sends `Transfer` to the funding holding, forwarding the
//! grant the transaction gave over it (the funding holding signs).

use lee_core::{
    account::{AccountId, Actor},
    program::{PdaSeed, ReceiveInput, Response, SyncMessage},
};
use oracle_register_core::{vault_seed, Message, RegisterState, LON_STAKE_AMOUNT, REGISTRY_SEED};

/// The registry PDA's account.
pub fn registry_account_id(program: &AccountId) -> AccountId {
    AccountId::for_public_pda(program, &PdaSeed::new(REGISTRY_SEED))
}

/// The registry actor (its PDA under the program).
pub fn registry_actor(program: AccountId) -> Actor {
    Actor::new(registry_account_id(&program), program)
}

/// The account of the stake vault of `oracle_key` (a holding at the token program).
pub fn vault_account_id(program: &AccountId, oracle_key: &[u8; 32]) -> AccountId {
    AccountId::for_public_pda(program, &PdaSeed::new(vault_seed(oracle_key)))
}

/// The handler the guest runs.
///
/// # Panics
/// On any refused message (wrong receiver, already initialized, owner not signing, oracle already
/// registered...). A panic refuses the message: the wallet's simulation reports it, and nothing
/// is sent.
pub fn handle_message(input: &ReceiveInput) -> Response {
    let message: Message = borsh::from_slice(&input.message).expect("message must decode");
    let program = input.receiver.program_account_id;
    assert_eq!(
        input.receiver,
        registry_actor(program),
        "messages must be sent to the registry PDA"
    );

    match message {
        Message::Initialize {
            owner,
            token_program,
            lon_definition,
        } => {
            assert!(input.pre_state.is_empty(), "registry already initialized");
            let owner_id = AccountId::new(owner);
            assert!(
                input.grants.iter().any(|g| g.account_id == owner_id),
                "the owner must sign Initialize"
            );
            Response::set_state(encode(&RegisterState::new(
                owner,
                token_program,
                lon_definition,
            )))
        }
        Message::Register {
            oracle_key,
            funding_holding,
        } => {
            let mut state = decode(input);
            state
                .insert_oracle(oracle_key)
                .unwrap_or_else(|e| panic!("{e}"));

            let token_program = AccountId::new(state.token_program);
            let funding_holding = Actor::new(AccountId::new(funding_holding), token_program);
            assert!(
                input.grants.contains(&funding_holding),
                "the funding holding must sign Register"
            );
            let vault = vault_account_id(&program, &oracle_key);

            Response::set_state(encode(&state))
                // Create the vault (no-op if it already is a LON holding)
                .send(
                    SyncMessage::new(
                        Actor::new(vault, token_program),
                        &token_core::Message::InitializeHolding {
                            definition: AccountId::new(state.lon_definition),
                        },
                    )
                    .with_pda_seeds([PdaSeed::new(vault_seed(&oracle_key))]),
                )
                // Stake: funding holding -> vault
                .send(
                    SyncMessage::new(
                        funding_holding,
                        &token_core::Message::Transfer {
                            to: vault,
                            amount: LON_STAKE_AMOUNT,
                        },
                    )
                    .with_grants([funding_holding]),
                )
        }
    }
}

fn decode(input: &ReceiveInput) -> RegisterState {
    assert!(!input.pre_state.is_empty(), "registry not initialized");
    borsh::from_slice(&input.pre_state).expect("registry state must decode")
}

fn encode(state: &RegisterState) -> Vec<u8> {
    borsh::to_vec(state).expect("borsh serialization is infallible")
}

#[cfg(test)]
mod tests {
    use super::*;
    use lee_core::account::ActorState;
    use std::collections::BTreeSet;

    const PROGRAM: AccountId = AccountId::new([9; 32]);
    const TOKEN_PROGRAM: [u8; 32] = [7; 32];
    const LON_DEFINITION: [u8; 32] = [5; 32];
    const OWNER: [u8; 32] = [4; 32];
    const FUNDING: [u8; 32] = [3; 32];
    const ORACLE_KEY: [u8; 32] = [42; 32];

    fn token_program() -> AccountId {
        AccountId::new(TOKEN_PROGRAM)
    }

    fn funding_actor() -> Actor {
        Actor::new(AccountId::new(FUNDING), token_program())
    }

    fn run_on(
        receiver: Actor,
        pre: Option<&RegisterState>,
        grants: BTreeSet<Actor>,
        message: &Message,
    ) -> Response {
        handle_message(&ReceiveInput {
            receiver,
            from: None,
            grants,
            pre_state: ActorState::from(pre.map(encode).unwrap_or_default()),
            message: borsh::to_vec(message).unwrap(),
        })
    }

    fn run(pre: Option<&RegisterState>, grants: BTreeSet<Actor>, message: &Message) -> Response {
        run_on(registry_actor(PROGRAM), pre, grants, message)
    }

    fn initialize() -> Message {
        Message::Initialize {
            owner: OWNER,
            token_program: TOKEN_PROGRAM,
            lon_definition: LON_DEFINITION,
        }
    }

    fn register(oracle_key: [u8; 32]) -> Message {
        Message::Register {
            oracle_key,
            funding_holding: FUNDING,
        }
    }

    fn owner_grant() -> BTreeSet<Actor> {
        [Actor::new(AccountId::new(OWNER), PROGRAM)].into()
    }

    fn initialized() -> RegisterState {
        RegisterState::new(OWNER, TOKEN_PROGRAM, LON_DEFINITION)
    }

    #[test]
    fn initialize_creates_the_registry() {
        let response = run(None, owner_grant(), &initialize());
        assert_eq!(response, Response::set_state(encode(&initialized())));
    }

    #[test]
    #[should_panic(expected = "the owner must sign")]
    fn initialize_requires_the_owner_signature() {
        let _refused = run(None, BTreeSet::new(), &initialize());
    }

    #[test]
    #[should_panic(expected = "already initialized")]
    fn initialize_only_once() {
        let _refused = run(Some(&initialized()), owner_grant(), &initialize());
    }

    #[test]
    #[should_panic(expected = "registry PDA")]
    fn messages_go_to_the_registry_only() {
        let other = Actor::new(AccountId::new([1; 32]), PROGRAM);
        let _refused = run_on(other, None, owner_grant(), &initialize());
    }

    #[test]
    #[should_panic(expected = "registry not initialized")]
    fn register_requires_an_initialized_registry() {
        let _refused = run(None, [funding_actor()].into(), &register(ORACLE_KEY));
    }

    #[test]
    fn register_inserts_the_key_and_stakes() {
        let response = run(
            Some(&initialized()),
            [funding_actor()].into(),
            &register(ORACLE_KEY),
        );

        let mut expected_state = initialized();
        expected_state.insert_oracle(ORACLE_KEY).unwrap();
        let vault = vault_account_id(&PROGRAM, &ORACLE_KEY);
        let expected = Response::set_state(encode(&expected_state))
            .send(
                SyncMessage::new(
                    Actor::new(vault, token_program()),
                    &token_core::Message::InitializeHolding {
                        definition: AccountId::new(LON_DEFINITION),
                    },
                )
                .with_pda_seeds([PdaSeed::new(vault_seed(&ORACLE_KEY))]),
            )
            .send(
                SyncMessage::new(
                    funding_actor(),
                    &token_core::Message::Transfer {
                        to: vault,
                        amount: LON_STAKE_AMOUNT,
                    },
                )
                .with_grants([funding_actor()]),
            );
        assert_eq!(response, expected);
    }

    #[test]
    #[should_panic(expected = "the funding holding must sign")]
    fn register_requires_the_funding_holding_signature() {
        // A grant over the funding account under another program is not enough
        let wrong_grant = Actor::new(AccountId::new(FUNDING), PROGRAM);
        let _refused = run(
            Some(&initialized()),
            [wrong_grant].into(),
            &register(ORACLE_KEY),
        );
    }

    #[test]
    #[should_panic(expected = "Oracle already registered")]
    fn register_refuses_a_registered_key() {
        let mut state = initialized();
        state.insert_oracle(ORACLE_KEY).unwrap();
        let _refused = run(
            Some(&state),
            [funding_actor()].into(),
            &register(ORACLE_KEY),
        );
    }

    #[test]
    fn vault_and_registry_accounts_differ() {
        assert_ne!(
            vault_account_id(&PROGRAM, &ORACLE_KEY),
            registry_account_id(&PROGRAM)
        );
    }
}
