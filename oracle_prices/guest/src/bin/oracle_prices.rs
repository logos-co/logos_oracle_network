//! The oracle_prices guest: runs the handler (raw: it also receives the clock's replies), one actor per run.

lee_core::actor_entrypoint!(raw oracle_prices_program::handle_message);
