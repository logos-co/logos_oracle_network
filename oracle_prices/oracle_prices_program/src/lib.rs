//! The oracle_prices program. Each run handles one message for one actor: the registry (feed
//! list) or a price feed, both public PDAs of the program.
//!
//! Submitting and finalizing need the current block id, which only the clock actor knows: the feed
//! stores the operation in its state (`in_flight`), asks the clock (`ReadBlockId`), and applies the
//! operation when the clock's reply comes back, in the same transaction.

use clock_core::Reply;
use lee_core::{
    account::{AccountId, Actor},
    program::{PdaSeed, ReceiveInput, Response, SyncMessage},
};
use oracle_prices_core::{
    feed_seed, AttestationStatus, AttestedPrice, FeedState, InFlightOp, Message, OraclePricesState,
    REGISTRY_SEED,
};

/// Address of the registry PDA of `program`.
pub fn registry_account_id(program: &AccountId) -> AccountId {
    AccountId::for_public_pda(program, &PdaSeed::new(REGISTRY_SEED))
}

/// Address of the feed PDA for `feed_id` of `program`.
pub fn feed_account_id(program: &AccountId, feed_id: &[u8; 32]) -> AccountId {
    AccountId::for_public_pda(program, &PdaSeed::new(feed_seed(feed_id)))
}

/// The registry actor of `program`.
pub fn registry_actor(program: AccountId) -> Actor {
    Actor::new(registry_account_id(&program), program)
}

/// The feed actor for `feed_id` of `program`.
pub fn feed_actor(program: AccountId, feed_id: &[u8; 32]) -> Actor {
    Actor::new(feed_account_id(&program, feed_id), program)
}

/// The handler the guest runs (raw: the clock's replies are not [`Message`]s).
///
/// # Panics
/// On any refused message (wrong actor, wrong sender, feed state error...). A panic refuses the
/// message: the wallet's simulation reports it, and nothing is sent.
pub fn handle_message(input: &ReceiveInput) -> Response {
    if input.from == Some(clock_core::clock_actor()) {
        return on_clock_reply(input);
    }
    let message: Message = borsh::from_slice(&input.message).expect("message must decode");
    let program = input.receiver.program_account_id;

    match message {
        Message::Initialize => {
            assert_eq!(
                input.receiver,
                registry_actor(program),
                "Initialize must be sent to the registry PDA"
            );
            assert!(input.pre_state.is_empty(), "registry already initialized");
            Response::set_state(encode(&OraclePricesState::Registry { feeds: vec![] }))
        }
        Message::InitializeFeed { feed_id } => {
            assert_eq!(
                input.receiver,
                registry_actor(program),
                "InitializeFeed must be sent to the registry PDA"
            );
            assert_ne!(
                feed_id, REGISTRY_SEED,
                "feed_id collides with the registry seed"
            );
            let OraclePricesState::Registry { mut feeds } = decode(input) else {
                panic!("registry actor holds no registry state");
            };
            assert!(!feeds.contains(&feed_id), "feed already initialized");
            feeds.push(feed_id);

            Response::set_state(encode(&OraclePricesState::Registry { feeds })).send(
                SyncMessage::new(
                    feed_actor(program, &feed_id),
                    &Message::CreateFeed { feed_id },
                )
                .with_pda_seeds([PdaSeed::new(feed_seed(&feed_id))]),
            )
        }
        Message::CreateFeed { feed_id } => {
            assert_eq!(
                input.from,
                Some(registry_actor(program)),
                "CreateFeed is only accepted from the registry"
            );
            assert_eq!(
                input.receiver,
                feed_actor(program, &feed_id),
                "CreateFeed sent to the wrong feed PDA"
            );
            assert!(input.pre_state.is_empty(), "feed already initialized");
            Response::set_state(encode(&OraclePricesState::Feed(FeedState::new(feed_id))))
        }
        Message::SubmitAttestation {
            feed_id,
            round,
            price,
            confidence,
            set_hash,
            proposer_oracle_id,
            proposer_channel_id,
            proposer_leaf_index,
            proposer_membership_proof,
            decimals,
        } => {
            // TODO:
            // pb: how to avoid an attacker to set a round too high?
            // TODO: proposer must authorize the TX + check membership proof
            //       (using proposer_channel_id, proposer_leaf_index & proposer_membership_proof)
            let _ = (
                proposer_channel_id,
                proposer_leaf_index,
                proposer_membership_proof,
            );

            let attestation = AttestedPrice {
                feed_id,
                price,
                decimals,
                round,
                confidence,
                status: AttestationStatus::Pending, // set by FeedState::submit
                set_hash,
                proposer_id: proposer_oracle_id,
                written_at: 0, // set by FeedState::submit
            };
            ask_clock(input, feed_id, InFlightOp::Submit(attestation))
        }
        Message::FinalizeAttestation { feed_id, round } => {
            ask_clock(input, feed_id, InFlightOp::Finalize { round })
        }
    }
}

/// Store `op` in the feed's state and ask the clock for the block id.
fn ask_clock(input: &ReceiveInput, feed_id: [u8; 32], op: InFlightOp) -> Response {
    let mut feed = decode_feed(input);
    assert_eq!(feed.feed_id, feed_id, "feed_id does not match the feed PDA");
    assert!(
        feed.in_flight.is_none(),
        "an operation is already in flight"
    );
    feed.in_flight = Some(op);
    Response::set_state(encode(&OraclePricesState::Feed(feed))).send_sync(
        clock_core::clock_actor(),
        &clock_core::Message::ReadBlockId { granularity: 1 },
    )
}

/// The clock's reply: apply the operation stored by [`ask_clock`].
fn on_clock_reply(input: &ReceiveInput) -> Response {
    let Reply::BlockId(now) = Reply::from_message(&input.message) else {
        panic!("oracle_prices reads only the clock's block id");
    };
    let mut feed = decode_feed(input);
    let op = feed
        .in_flight
        .take()
        .expect("clock reply without an operation in flight");
    let result = match op {
        InFlightOp::Submit(attestation) => feed.submit(attestation, now),
        InFlightOp::Finalize { round } => feed.finalize(round, now),
    };
    if let Err(e) = result {
        panic!("{e} (code {})", e.code());
    }
    Response::set_state(encode(&OraclePricesState::Feed(feed)))
}

fn decode(input: &ReceiveInput) -> OraclePricesState {
    assert!(!input.pre_state.is_empty(), "actor not initialized");
    borsh::from_slice(&input.pre_state).expect("oracle_prices state must decode")
}

fn decode_feed(input: &ReceiveInput) -> FeedState {
    match decode(input) {
        OraclePricesState::Feed(feed) => feed,
        OraclePricesState::Registry { .. } => panic!("not a feed actor"),
    }
}

fn encode(state: &OraclePricesState) -> Vec<u8> {
    borsh::to_vec(state).expect("borsh serialization is infallible")
}

#[cfg(test)]
mod tests {
    use super::*;
    use lee_core::account::ActorState;
    use oracle_prices_core::DISPUTE_WINDOW_BLOCKS;

    const PROGRAM: AccountId = AccountId::new([9; 32]);
    const FEED_ID: [u8; 32] = [7; 32];

    fn input(
        receiver: Actor,
        from: Option<Actor>,
        state: Option<&OraclePricesState>,
        message: Vec<u8>,
    ) -> ReceiveInput {
        ReceiveInput {
            receiver,
            from,
            grants: Default::default(),
            pre_state: ActorState::from(state.map(encode).unwrap_or_default()),
            message,
        }
    }

    fn msg(message: &Message) -> Vec<u8> {
        borsh::to_vec(message).unwrap()
    }

    fn state_of(response: &Response) -> OraclePricesState {
        borsh::from_slice(response.post_state.as_ref().unwrap()).unwrap()
    }

    fn feed_of(response: &Response) -> FeedState {
        match state_of(response) {
            OraclePricesState::Feed(feed) => feed,
            other => panic!("not a feed: {other:?}"),
        }
    }

    fn submit(round: u64, price: u64) -> Message {
        Message::SubmitAttestation {
            feed_id: FEED_ID,
            round,
            price,
            confidence: 1,
            set_hash: [1; 32],
            proposer_oracle_id: [2; 32],
            proposer_channel_id: [3; 32],
            proposer_leaf_index: 0,
            proposer_membership_proof: vec![],
            decimals: 8,
        }
    }

    /// Run `message` on the feed, then the clock's reply at block `now`: the final state.
    fn run_with_clock(feed: FeedState, message: &Message, now: u64) -> FeedState {
        let actor = feed_actor(PROGRAM, &FEED_ID);
        let first = handle_message(&input(
            actor,
            None,
            Some(&OraclePricesState::Feed(feed)),
            msg(message),
        ));
        assert_eq!(
            first.sync_messages,
            vec![SyncMessage::new(
                clock_core::clock_actor(),
                &clock_core::Message::ReadBlockId { granularity: 1 }
            )]
        );
        let staged = state_of(&first);
        let reply = handle_message(&input(
            actor,
            Some(clock_core::clock_actor()),
            Some(&staged),
            borsh::to_vec(&Reply::BlockId(now)).unwrap(),
        ));
        assert!(reply.sync_messages.is_empty());
        feed_of(&reply)
    }

    #[test]
    fn initialize_creates_an_empty_registry() {
        let r = handle_message(&input(
            registry_actor(PROGRAM),
            None,
            None,
            msg(&Message::Initialize),
        ));
        assert_eq!(state_of(&r), OraclePricesState::Registry { feeds: vec![] });
    }

    #[test]
    #[should_panic(expected = "already initialized")]
    fn initialize_twice_is_refused() {
        let _ = handle_message(&input(
            registry_actor(PROGRAM),
            None,
            Some(&OraclePricesState::Registry { feeds: vec![] }),
            msg(&Message::Initialize),
        ));
    }

    #[test]
    #[should_panic(expected = "registry PDA")]
    fn initialize_elsewhere_is_refused() {
        let _ = handle_message(&input(
            feed_actor(PROGRAM, &FEED_ID),
            None,
            None,
            msg(&Message::Initialize),
        ));
    }

    #[test]
    fn initialize_feed_records_it_and_creates_the_feed_pda() {
        let r = handle_message(&input(
            registry_actor(PROGRAM),
            None,
            Some(&OraclePricesState::Registry { feeds: vec![] }),
            msg(&Message::InitializeFeed { feed_id: FEED_ID }),
        ));
        assert_eq!(
            state_of(&r),
            OraclePricesState::Registry {
                feeds: vec![FEED_ID]
            }
        );
        assert_eq!(
            r.sync_messages,
            vec![SyncMessage::new(
                feed_actor(PROGRAM, &FEED_ID),
                &Message::CreateFeed { feed_id: FEED_ID }
            )
            .with_pda_seeds([PdaSeed::new(FEED_ID)])]
        );
        // The seed derives the feed's address
        assert_eq!(
            AccountId::for_public_pda(&PROGRAM, &PdaSeed::new(FEED_ID)),
            feed_account_id(&PROGRAM, &FEED_ID)
        );
    }

    #[test]
    #[should_panic(expected = "feed already initialized")]
    fn initialize_feed_twice_is_refused() {
        let _ = handle_message(&input(
            registry_actor(PROGRAM),
            None,
            Some(&OraclePricesState::Registry {
                feeds: vec![FEED_ID],
            }),
            msg(&Message::InitializeFeed { feed_id: FEED_ID }),
        ));
    }

    #[test]
    fn create_feed_from_the_registry() {
        let r = handle_message(&input(
            feed_actor(PROGRAM, &FEED_ID),
            Some(registry_actor(PROGRAM)),
            None,
            msg(&Message::CreateFeed { feed_id: FEED_ID }),
        ));
        assert_eq!(feed_of(&r), FeedState::new(FEED_ID));
    }

    #[test]
    #[should_panic(expected = "only accepted from the registry")]
    fn create_feed_from_anyone_else_is_refused() {
        let _ = handle_message(&input(
            feed_actor(PROGRAM, &FEED_ID),
            None,
            None,
            msg(&Message::CreateFeed { feed_id: FEED_ID }),
        ));
    }

    #[test]
    fn submit_then_finalize_through_the_clock() {
        let feed = run_with_clock(FeedState::new(FEED_ID), &submit(1, 100), 10);
        assert!(feed.in_flight.is_none());
        let pending = feed.pending.as_ref().unwrap();
        assert_eq!(pending.status, AttestationStatus::Pending);
        assert_eq!(pending.written_at, 10);
        assert_eq!(pending.price, 100);
        assert_eq!(pending.proposer_id, [2; 32]);

        let feed = run_with_clock(
            feed,
            &Message::FinalizeAttestation {
                feed_id: FEED_ID,
                round: 1,
            },
            10 + DISPUTE_WINDOW_BLOCKS,
        );
        assert!(feed.pending.is_none());
        assert_eq!(
            feed.last_final.as_ref().unwrap().status,
            AttestationStatus::Final
        );
    }

    #[test]
    #[should_panic(expected = "Dispute window for round 1 still open")]
    fn finalize_in_the_dispute_window_is_refused() {
        let feed = run_with_clock(FeedState::new(FEED_ID), &submit(1, 100), 10);
        let _ = run_with_clock(
            feed,
            &Message::FinalizeAttestation {
                feed_id: FEED_ID,
                round: 1,
            },
            10 + DISPUTE_WINDOW_BLOCKS - 1,
        );
    }

    #[test]
    #[should_panic(expected = "feed_id does not match")]
    fn submit_with_another_feed_id_is_refused() {
        let mut other = FeedState::new([8; 32]);
        other.feed_id = [8; 32];
        let _ = run_with_clock(other, &submit(1, 100), 10);
    }

    #[test]
    #[should_panic(expected = "already in flight")]
    fn a_second_operation_in_flight_is_refused() {
        let mut feed = FeedState::new(FEED_ID);
        feed.in_flight = Some(InFlightOp::Finalize { round: 1 });
        let _ = run_with_clock(feed, &submit(1, 100), 10);
    }

    #[test]
    #[should_panic(expected = "without an operation in flight")]
    fn a_stray_clock_reply_is_refused() {
        let _ = handle_message(&input(
            feed_actor(PROGRAM, &FEED_ID),
            Some(clock_core::clock_actor()),
            Some(&OraclePricesState::Feed(FeedState::new(FEED_ID))),
            borsh::to_vec(&Reply::BlockId(10)).unwrap(),
        ));
    }
}
