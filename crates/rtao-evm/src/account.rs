use crate::{EvmError, Result};
use alloy_primitives::{Address, B256, Signature, eip191_hash_message};
use k256::{
    FieldBytes,
    ecdsa::{RecoveryId, Signature as K256Signature, SigningKey, VerifyingKey},
};
use std::{fmt, str::FromStr};
use zeroize::Zeroizing;

/// A local secp256k1 account with an optional signing chain ID.
#[derive(Clone)]
pub struct EvmAccount {
    key: SigningKey,
    address: Address,
    chain_id: Option<u64>,
}

impl EvmAccount {
    pub(crate) fn from_signing_key(key: SigningKey) -> Self {
        let address = public_address(key.verifying_key());
        Self {
            key,
            address,
            chain_id: None,
        }
    }

    /// Import a 32-byte secp256k1 private scalar.
    pub fn from_slice(bytes: &[u8]) -> std::result::Result<Self, k256::ecdsa::Error> {
        SigningKey::from_slice(bytes).map(Self::from_signing_key)
    }

    /// Generate a secp256k1 account with operating-system randomness.
    pub fn random() -> Result<Self> {
        let mut scalar = Zeroizing::new([0u8; 32]);
        for _ in 0..32 {
            getrandom::fill(scalar.as_mut())
                .map_err(|_| EvmError::Crypto("operating-system randomness unavailable".into()))?;
            if let Ok(account) = Self::from_slice(scalar.as_ref()) {
                return Ok(account);
            }
        }
        Err(EvmError::Crypto(
            "could not generate a secp256k1 private key".into(),
        ))
    }

    /// Ethereum address of this account.
    pub const fn address(&self) -> Address {
        self.address
    }

    /// The optional chain ID this signer is restricted to.
    pub const fn chain_id(&self) -> Option<u64> {
        self.chain_id
    }

    /// Set or clear the signer's chain ID restriction.
    pub fn set_chain_id(&mut self, chain_id: Option<u64>) {
        self.chain_id = chain_id;
    }

    /// Export the raw private scalar.
    ///
    /// Callers should erase their copy when finished.
    pub fn to_bytes(&self) -> B256 {
        let scalar = Zeroizing::new(self.to_field_bytes());
        B256::from_slice(&scalar[..])
    }

    /// Export the private scalar as field bytes.
    ///
    /// Callers should erase their copy when finished.
    pub fn to_field_bytes(&self) -> FieldBytes {
        self.key.to_bytes()
    }

    /// Sign an EIP-191 message.
    pub fn sign_message_sync(&self, message: &[u8]) -> Result<Signature> {
        self.sign_hash_sync(&eip191_hash_message(message))
    }

    /// Sign a precomputed 32-byte Ethereum digest.
    pub fn sign_hash_sync(&self, hash: &B256) -> Result<Signature> {
        let (signature, recovery) = self.key.sign_prehash_recoverable(hash.as_slice());
        if recovery.is_x_reduced() {
            return Err(EvmError::Crypto(
                "unsupported Ethereum recovery identifier".into(),
            ));
        }
        Ok(Signature::from_bytes_and_parity(
            &signature.to_bytes(),
            recovery.is_y_odd(),
        ))
    }
}

impl fmt::Debug for EvmAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EvmAccount")
            .field("address", &self.address)
            .field("chain_id", &self.chain_id)
            .finish_non_exhaustive()
    }
}

impl FromStr for EvmAccount {
    type Err = EvmError;

    fn from_str(value: &str) -> Result<Self> {
        crate::keys::account_from_private_key(value)
    }
}

fn public_address(key: &VerifyingKey) -> Address {
    let point = key.to_sec1_point(false);
    Address::from_raw_public_key(&point.as_bytes()[1..])
}

pub(crate) fn recover_owner(hash: &B256, raw: &[u8]) -> Option<Address> {
    let signature = Signature::from_raw(raw).ok()?;
    let signature = signature.normalize_s().unwrap_or(signature);
    let bytes = signature.as_rsy();
    let scalar = K256Signature::from_slice(&bytes[..64]).ok()?;
    let recovery = RecoveryId::new(signature.v(), false);
    let key = VerifyingKey::recover_from_prehash(hash.as_slice(), &scalar, recovery).ok()?;
    Some(public_address(&key))
}
