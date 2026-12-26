// Derived from RaoFoundation/subtensor sdk/python/bittensor/wallets.py @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/wallets.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
//! Message operations share the wallet's authenticated private-key reader.

use crate::{Wallet, WalletError};
use rtao_signer::SignerRole;
#[cfg(feature = "encrypted")]
use zeroize::Zeroizing;

/// Public signer identity and a bare lowercase signature over exact UTF-8 bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedMessage {
    /// Bittensor SS58 signer address.
    pub ss58: String,
    /// A 64-byte signature encoded without a `0x` prefix.
    pub signature: String,
}

/// Public sealed-box ciphertext and its requested recipient.
#[cfg(feature = "encrypted")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncryptedMessage {
    /// `0x`-prefixed sealed-box ciphertext.
    pub ciphertext: String,
    /// Recipient address, in the supplied spelling.
    pub recipient: String,
}

/// [`verify_message_as`] without a trusted scheme (D-173).
///
/// Python v488 and later never assume a scheme: a receiving address verifies
/// under the scheme its descriptor names, and a bare SS58 address, which
/// carries no scheme, is refused, so it returns false here (Python raises).
/// Before D-173 this assumed Sr25519 for a bare SS58 address. Malformed hex
/// or addresses return false.
#[deprecated(
    since = "0.1.0",
    note = "a bare SS58 address never verifies without a trusted scheme; use verify_message_as with the sender's crypto type"
)]
#[doc(alias = "bittensor.wallets.verify_message")]
pub fn verify_message(message: &str, signature: &str, ss58_address: &str) -> bool {
    verify_message_as(message, signature, ss58_address, None).unwrap_or(false)
}

fn require_message_scheme(code: u8) -> Result<(), WalletError> {
    use rtao_primitives::AuthorityType;
    if AuthorityType::try_from(code).is_ok_and(AuthorityType::is_post_quantum) {
        return Err(WalletError::Core(rtao_core::CoreError::Crypto(
            "post-quantum message verification is not supported".into(),
        )));
    }
    Ok(())
}

/// Python `verify_message(message, signature, address, crypto_type)`:
/// verify with a trusted scheme, never one inferred from the signature.
///
/// A receiving address binds its descriptor's scheme (a different
/// `crypto_type` fails). A bare SS58 address requires `crypto_type` from
/// trusted configuration or the account registry and refuses without one.
/// Post-quantum keys have no arbitrary message signatures. An explicit
/// post-quantum scheme returns an error before parsing the address. A
/// trusted classical scheme that disagrees with the descriptor returns
/// false. Otherwise the descriptor's scheme must support messages before
/// signature decoding. Malformed signatures for supported keys return false.
#[doc(alias = "bittensor.wallets.verify_message")]
pub fn verify_message_as(
    message: &str,
    signature: &str,
    address: &str,
    crypto_type: Option<u8>,
) -> Result<bool, WalletError> {
    if let Some(code) = crypto_type {
        require_message_scheme(code)?;
    }
    let Ok(recipient) = rtao_primitives::receiving::parse_recipient(address) else {
        return Ok(false);
    };
    let decode = || python_hex(signature.strip_prefix("0x").unwrap_or(signature));
    if let Some(descriptor) = recipient.descriptor {
        let Ok(key) = rtao_core::keys::Keypair::from_hashed_descriptor(
            &descriptor,
            rtao_core::keys::DEFAULT_SS58_FORMAT,
        ) else {
            return Ok(false);
        };
        if crypto_type.is_some_and(|crypto| crypto != key.crypto_type()) {
            return Ok(false);
        }
        require_message_scheme(key.crypto_type())?;
        return Ok(
            decode().is_some_and(|raw| key.verify(message.as_bytes(), &raw).unwrap_or(false))
        );
    }
    let Some(crypto) = crypto_type else {
        return Err(WalletError::Core(rtao_core::CoreError::Crypto(
            "bare SS58 verification requires a trusted crypto_type (--crypto-type), or use a descriptor-bearing receiving address".into(),
        )));
    };
    let Some(raw) = decode() else {
        return Ok(false);
    };
    Ok(rtao_core::keys::verify(message.as_bytes(), &raw, address, crypto).unwrap_or(false))
}

// bytes.fromhex skips ASCII whitespace between complete byte pairs, but not
// between the two nibbles of one byte. The input remains bounded before any
// allocation. Ciphertext and signature bytes are public.
fn python_hex(encoded: &str) -> Option<Vec<u8>> {
    const MAX_HEX_BYTES: usize = 32 * 1024 * 1024;
    if encoded.len() > MAX_HEX_BYTES {
        return None;
    }
    let nibble = |byte: u8| match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    };
    let mut bytes = encoded.bytes();
    let mut result = Vec::with_capacity(encoded.len() / 2);
    while let Some(first) = bytes.next() {
        if matches!(first, b' ' | b'\t'..=b'\r') {
            continue;
        }
        result.push(nibble(first)?.checked_mul(16)? + nibble(bytes.next()?)?);
    }
    Some(result)
}

/// Encrypt exact UTF-8 text for an ed25519 recipient using the core sealed box.
///
/// The optional `encrypted` capability enables host cryptography. Plaintext is
/// copied directly into a zeroizing allocation before offloading.
#[cfg(feature = "encrypted")]
#[doc(alias = "bittensor.wallets.encrypt_message")]
pub async fn encrypt_message(
    message: &str,
    recipient_ss58: &str,
) -> Result<EncryptedMessage, WalletError> {
    let message = Zeroizing::new(message.as_bytes().to_vec());
    let recipient = recipient_ss58.to_owned();
    let result_recipient = recipient.clone();
    let bytes = rtao_core::offload(move || {
        rtao_core::keys::Keypair::encrypt_for(&recipient, &message, 0).map_err(WalletError::from)
    })
    .await
    .map_err(|_| WalletError::Blocking("message encryption task failed".into()))??;
    Ok(EncryptedMessage {
        ciphertext: format!("0x{}", hex::encode(bytes)),
        recipient: result_recipient,
    })
}

impl Wallet {
    /// Sign exact UTF-8 message bytes with the selected local wallet key.
    ///
    /// A hashed key needs its finalized generation:
    /// [`Self::sign_message_at`]. A post-quantum key is refused, as upstream.
    #[doc(alias = "bittensor.wallets.sign_message")]
    pub async fn sign_message(
        &self,
        message: &str,
        role: SignerRole,
    ) -> Result<SignedMessage, WalletError> {
        self.sign_message_at(message, role, None).await
    }

    /// Python `sign_message(..., hashed_generation=)` (D-173): sign with the
    /// selected local wallet key; a hashed SR/ED key signs at
    /// `hashed_generation`, which the caller read from the account's
    /// finalized `HashedAccounts` record after checking its descriptor, and
    /// must be at least one (generation zero's signatures would reveal the
    /// original identity key). A classical key ignores the generation; a
    /// post-quantum key is refused (upstream defines no post-quantum message
    /// signature).
    #[doc(alias = "bittensor.wallets.sign_message_key")]
    pub async fn sign_message_at(
        &self,
        message: &str,
        role: SignerRole,
        hashed_generation: Option<u64>,
    ) -> Result<SignedMessage, WalletError> {
        let crypto =
            |message: &str| WalletError::Core(rtao_core::CoreError::Crypto(message.into()));
        let signer = self.state(role).unlock().await?;
        let signature = match signer.authority() {
            Some(authority) if authority.authority_type().is_post_quantum() => {
                return Err(crypto(
                    "post-quantum arbitrary message signing is not supported. A coldkey can publish the text publicly on chain with `rtao tx remark`",
                ));
            }
            Some(authority) => {
                let generation = hashed_generation.filter(|generation| *generation >= 1).ok_or_else(|| {
                    crypto("hashed message signing requires a finalized transaction retiring generation zero first")
                })?;
                authority
                    .sign_message(generation, message.as_bytes())
                    .await
                    .map_err(|_| crypto("message signing failed"))?
            }
            None => signer
                .sign_raw(message.as_bytes())
                .await
                .map_err(|_| crypto("message signing failed"))?
                .to_vec(),
        };
        Ok(SignedMessage {
            ss58: signer.account().to_string(),
            signature: hex::encode(signature),
        })
    }

    /// Decrypt a bare or `0x`-prefixed sealed box into a guarded UTF-8 string.
    ///
    /// Password selection and KDF/keyfile parsing use the same implementation
    /// as signing. Private keys and plaintext never leave as ordinary owned
    /// strings. Encrypted hotkeys follow the same unlock policy as signing.
    #[cfg(feature = "encrypted")]
    #[doc(alias = "bittensor.wallets.decrypt_message")]
    #[cfg_attr(docsrs, doc(cfg(feature = "encrypted")))]
    pub async fn decrypt_message(
        &self,
        ciphertext_hex: &str,
        use_hotkey: bool,
    ) -> Result<secrecy::SecretString, WalletError> {
        const MAX_CIPHERTEXT_HEX: usize = 32 * 1024 * 1024;
        let encoded = ciphertext_hex.strip_prefix("0x").unwrap_or(ciphertext_hex);
        if encoded.len() > MAX_CIPHERTEXT_HEX {
            return Err(WalletError::Core(rtao_core::CoreError::Crypto(
                "message ciphertext exceeds 16 MiB".into(),
            )));
        }
        let bytes = python_hex(encoded).ok_or_else(|| {
            WalletError::Core(rtao_core::CoreError::Crypto(
                "ciphertext must be hexadecimal".into(),
            ))
        })?;
        let role = if use_hotkey {
            SignerRole::Hotkey
        } else {
            SignerRole::Coldkey
        };
        self.state(role).decrypt_message_bytes(bytes).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn python_hex_whitespace_is_allowed_only_between_byte_pairs() {
        assert_eq!(
            python_hex("\t01 ab\nCD\x0bfe\x0c00\r"),
            Some(vec![1, 171, 205, 254, 0])
        );
        assert_eq!(python_hex("a b"), None);
        assert_eq!(python_hex("01\u{85}ab"), None);
        assert_eq!(python_hex("f"), None);
    }

    #[test]
    fn oversized_message_hex_refuses_before_decoding() {
        let encoded = "0".repeat(32 * 1024 * 1024 + 1);
        assert!(python_hex(&encoded).is_none());
    }
}
