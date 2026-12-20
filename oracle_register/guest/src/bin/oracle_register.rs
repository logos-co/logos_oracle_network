//! The oracle_register guest: decodes the message and runs the handler, one actor per run.

lee_core::actor_entrypoint!(raw oracle_register_program::handle_message);
