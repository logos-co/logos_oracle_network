//! Types shared by the oracle_register program and its clients: the messages it accepts, the
//! state it keeps, and the oracle merkle tree.
//!
//! Actors of the program:
//! - the **registry**: the program's public PDA with seed [`REGISTRY_SEED`], holding the
//!   [`RegisterState`] (registered oracle keys and their merkle tree);
//! - one **vault** per registered oracle key: the program's public PDA with seed
//!   [`vault_seed`], a holding of the LON token at the token program (the stake).
//!
//! Borsh encodes an enum variant as a leading tag byte, so the message enum is append-only: add
//! variants at the end, never reorder or edit existing ones.

pub mod imt;
#[cfg(test)]
mod rs_merkle_utils;

use borsh::{BorshDeserialize, BorshSerialize};
use tiny_keccak::{Hasher as _, Keccak};

use crate::imt::{OracleMerkleTree, TREE_CAPACITY};

/// PDA seed of the registry actor: `b"oracle_register"`, zero-padded to 32 bytes.
pub const REGISTRY_SEED: [u8; 32] = {
    let name = b"oracle_register";
    let mut seed = [0u8; 32];
    let mut i = 0;
    while i < name.len() {
        seed[i] = name[i];
        i += 1;
    }
    seed
};

/// Domain of the vault seeds (see [`vault_seed`]).
const VAULT_SEED_DOMAIN: &[u8] = b"oracle_register_vault";

/// PDA seed of the stake vault of `oracle_key`: keccak256(`b"oracle_register_vault"` ‖ oracle_key).
pub fn vault_seed(oracle_key: &[u8; 32]) -> [u8; 32] {
    let mut hasher = Keccak::v256();
    hasher.update(VAULT_SEED_DOMAIN);
    hasher.update(oracle_key);
    let mut seed = [0u8; 32];
    hasher.finalize(&mut seed);
    seed
}

/// Amount of LON tokens staked (moved to the oracle vault) when registering.
pub const LON_STAKE_AMOUNT: u128 = 3;

/// What the program accepts.
#[cfg_attr(feature = "idl", spel_attrs::message)]
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum Message {
    /// Create the registry. Sent to the registry PDA (seed `REGISTRY_SEED`), once. `owner` must
    /// sign the transaction. `token_program` is the token program's address and
    /// `lon_definition` the LON token definition account: the stake is in LON.
    Initialize {
        owner: [u8; 32],
        token_program: [u8; 32],
        lon_definition: [u8; 32],
    },
    /// Register an oracle node (`oracle_key`) and stake `LON_STAKE_AMOUNT` LON. Sent to the
    /// registry. `funding_holding` is a LON holding (token program actor) that must sign the
    /// transaction: the stake moves from it to the oracle's vault PDA, which the registry
    /// initializes. Declare the funding holding, the vault and the LON definition (all at the
    /// token program).
    // Note: let everyone register (for now)
    Register {
        oracle_key: [u8; 32],
        funding_holding: [u8; 32],
    },
}

/// The registry's state.
#[cfg_attr(feature = "idl", spel_attrs::state)]
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct RegisterState {
    /// The owner (signed `Initialize`)
    pub owner: [u8; 32],
    /// The token program address
    pub token_program: [u8; 32],
    /// The LON token definition account
    pub lon_definition: [u8; 32],
    pub mtree: OracleMerkleTree,
    // Note: with tree depth of 10, this is 32 * 1024 -> 32Kb so ok
    pub registered: [[u8; 32]; 1024], // TREE_CAPACITY
}

impl RegisterState {
    pub fn new(owner: [u8; 32], token_program: [u8; 32], lon_definition: [u8; 32]) -> Self {
        Self {
            owner,
            token_program,
            lon_definition,
            mtree: OracleMerkleTree::default(),
            registered: [[0u8; 32]; TREE_CAPACITY],
        }
    }

    /// The registered oracle keys (in merkle tree order).
    pub fn registered_keys(&self) -> &[[u8; 32]] {
        &self.registered[..self.mtree.len()]
    }

    pub fn is_registered(&self, key: &[u8; 32]) -> bool {
        self.registered_keys().contains(key)
    }

    /// Insert an oracle key in the merkle tree (refused if already registered or tree full).
    pub fn insert_oracle(&mut self, leaf: [u8; 32]) -> Result<(), &'static str> {
        if self.is_registered(&leaf) {
            return Err("Oracle already registered");
        }
        let registered_index = self.mtree.len();
        self.mtree.insert_oracle(leaf)?;
        self.registered[registered_index] = leaf;
        Ok(())
    }
}

impl Default for RegisterState {
    fn default() -> Self {
        Self::new([0; 32], [0; 32], [0; 32])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imt;
    use crate::rs_merkle_utils::Keccak256Algorithm;
    use rs_merkle::{proof_serializers, MerkleTree};

    #[test]
    fn test_registry_seed() {
        assert_eq!(&REGISTRY_SEED[..15], b"oracle_register");
        assert!(REGISTRY_SEED[15..].iter().all(|b| *b == 0));
    }

    #[test]
    fn test_vault_seed() {
        assert_ne!(vault_seed(&[1; 32]), vault_seed(&[2; 32]));
        assert_ne!(vault_seed(&[0; 32]), REGISTRY_SEED);
    }

    #[test]
    fn test_insert_oracle_refuses_duplicate() {
        let mut reg_state = RegisterState::default();
        reg_state.insert_oracle([1; 32]).unwrap();
        assert!(reg_state.insert_oracle([1; 32]).is_err());
        assert_eq!(reg_state.registered_keys(), &[[1; 32]]);
        assert!(reg_state.is_registered(&[1; 32]));
        assert!(!reg_state.is_registered(&[0; 32]));
    }

    #[test]
    fn rs_merkle_tree_proof() {
        // Check the RegisterState keep tracks of register oracles
        // and we can compute the correct merkle proof

        let mut reg_state = RegisterState::default();

        let leaf_1 = [1; 32];
        let leaf_2 = [42; 32];
        let leaf_3 = [33; 32];
        reg_state.insert_oracle(leaf_1).unwrap();
        reg_state.insert_oracle(leaf_2).unwrap();
        reg_state.insert_oracle(leaf_3).unwrap();

        assert_eq!(reg_state.mtree.next_index, 3);

        let mut reference_tree_leaves = vec![[0u8; 32]; imt::OracleMerkleTree::capacity()];
        reference_tree_leaves[0] = leaf_1;
        reference_tree_leaves[1] = leaf_2;
        reference_tree_leaves[2] = leaf_3;
        let reference_tree = MerkleTree::<Keccak256Algorithm>::from_leaves(&reference_tree_leaves);

        assert_eq!(reference_tree.root().unwrap(), reg_state.mtree.current_root);

        let leaf_indices = [0, 1];
        let reference_tree_mproof = reference_tree.proof(&leaf_indices);

        let proof_2 = {
            let mt = MerkleTree::<Keccak256Algorithm>::from_leaves(&reg_state.registered);
            mt.proof(&leaf_indices)
        };

        assert_eq!(
            reference_tree_mproof.serialize::<proof_serializers::DirectHashesOrder>(),
            proof_2.serialize::<proof_serializers::DirectHashesOrder>()
        );
    }
}
