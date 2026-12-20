use serde::{Deserialize, Serialize};

/// `oracle_prices` contract info (indexer). Accounts are base58 (LEZ account ids).
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct PricesContractInfo {
    /// Address of the deployed `oracle_prices` program (its header account, printed by `spel deploy`)
    #[serde(with = "bs58_32_bytes")]
    pub oracle_prices_program: [u8; 32],
    /// A funded public account of the wallet, paying the transaction fees
    #[serde(with = "bs58_32_bytes")]
    pub fee_payer: [u8; 32],
}

/// `oracle_register` contract info (sequencer & indexer).
///
/// Accounts are base58 (LEZ account ids).
/// Note: the registry PDA and the stake vault are derived from the program address, the token
/// program and the LON token definition are read from the registry state.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct RegisterContractInfo {
    /// Address of the deployed `oracle_register` program (its header account, printed by `spel deploy`)
    #[serde(with = "bs58_32_bytes")]
    pub oracle_register_program: [u8; 32],
    /// A LON holding of the wallet (signs), funding the stake when the oracle node registers
    #[serde(with = "bs58_32_bytes")]
    pub oracle_node_funding_account: [u8; 32],
    /// A funded public account of the wallet, paying the transaction fees
    #[serde(with = "bs58_32_bytes")]
    pub fee_payer: [u8; 32],
}

pub mod hex_32_bytes {
    use serde::{Deserialize, Deserializer, Serializer};

    // Converts the [u8; 32] array into a hex string for JSON
    pub fn serialize<S>(bytes: &[u8; 32], serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let hex_string = hex::encode(bytes);
        serializer.serialize_str(&hex_string)
    }

    // Converts the JSON hex string back into a [u8; 32] array
    pub fn deserialize<'de, D>(deserializer: D) -> Result<[u8; 32], D::Error>
    where
        D: Deserializer<'de>,
    {

        let s: String = Deserialize::deserialize(deserializer)?;

        // TODO: remove this?
        let clean_s = s.strip_prefix("0x").unwrap_or(&s);

        // Decode the hex string into a Vec<u8>
        let decoded = hex::decode(clean_s).map_err(serde::de::Error::custom)?;

        // Ensure it is exactly 32 bytes and convert it to a fixed array
        decoded.try_into().map_err(|_| {
            serde::de::Error::custom("Hex string must represent exactly 32 bytes")
        })
    }
}

pub mod bs58_32_bytes {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S>(bytes: &[u8; 32], serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let s = bs58::encode(bytes).into_string();
        serializer.serialize_str(&s)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<[u8; 32], D::Error>
    where
        D: Deserializer<'de>,
    {
        let s: String = Deserialize::deserialize(deserializer)?;
        let decoded = bs58::decode(&s)
            .into_vec()
            .map_err(serde::de::Error::custom)?;

        decoded.try_into().map_err(|_| {
            serde::de::Error::custom("Base58 string must decode to exactly 32 bytes")
        })
    }
}
