// Derived from RaoFoundation/subtensor sdk/python/bittensor/wallet.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/signing.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
//! The btcli directory layout and explicit creation/regeneration operations.

use crate::{
    ColdkeyFile, HotkeyFile, Overwrite, PasswordSources, PublicKeyInfo, WalletError, WriteOptions,
    files::{atomic_write_locked, public_account},
    signer_error,
};
use rtao_core::keyfile_json::{SecretInput, redacted_derivation_error};
use rtao_core::keys::Keypair;
use rtao_signer::{
    AccountId, BoxFuture, Coldkey, CryptoType, DynKeySource, Hotkey, KeySource, KeyView, Signer,
    SignerError, SignerRole,
};
use secrecy::{ExposeSecret, SecretString};
use std::{
    fmt,
    path::{Path, PathBuf},
    sync::Arc,
};
use zeroize::Zeroizing;

pub(crate) fn expand_user(path: &Path) -> Result<PathBuf, WalletError> {
    if path == Path::new("~") || path.starts_with("~/") {
        let home = std::env::var_os("HOME").ok_or_else(|| {
            WalletError::InvalidName("cannot expand wallet path without HOME".into())
        })?;
        let suffix = path
            .strip_prefix("~")
            .map_err(|_| WalletError::InvalidName("invalid home-relative wallet path".into()))?;
        return Ok(PathBuf::from(home).join(suffix));
    }
    Ok(path.to_owned())
}
/// Immutable public wallet layout; it cannot unlock keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WalletRef {
    name: String,
    hotkey: String,
    path: PathBuf,
}
impl WalletRef {
    /// Resolve Python's `wallet/hotkey` shorthand and an explicit wallet root.
    ///
    /// The library does not consult `BT_WALLET_PATH`.
    pub fn new(
        name: impl Into<String>,
        hotkey: impl Into<String>,
        path: impl Into<PathBuf>,
    ) -> Result<Self, WalletError> {
        let mut name = name.into();
        let mut hotkey = hotkey.into();
        if name.contains('/') {
            if hotkey != "default" {
                return Err(WalletError::InvalidName("give the hotkey either in the name ('cold/hot') or as the hotkey= argument, not both".into()));
            }
            let compound = name.clone();
            let (cold, hot) = compound
                .split_once('/')
                .ok_or_else(|| WalletError::InvalidName("invalid compound wallet name".into()))?;
            if cold.is_empty() || hot.is_empty() || hot.contains('/') {
                return Err(WalletError::InvalidName(format!(
                    "invalid wallet name {}: expected 'wallet/hotkey' with exactly one slash and both parts non-empty",
                    rtao_primitives::pyfmt::string_repr(&compound)
                )));
            }
            name = cold.into();
            hotkey = hot.into();
        }
        for (label, segment) in [("wallet", &name), ("hotkey", &hotkey)] {
            if segment.is_empty()
                || segment == "."
                || segment == ".."
                || Path::new(segment).components().count() != 1
                || segment.contains(std::path::MAIN_SEPARATOR)
            {
                return Err(WalletError::InvalidName(format!(
                    "invalid {label} name: expected one non-empty path component"
                )));
            }
        }
        Ok(Self {
            name,
            hotkey,
            path: expand_user(&path.into())?,
        })
    }
    /// Construct the Python defaults under `~/.bittensor/wallets`.
    pub fn default_wallet() -> Result<Self, WalletError> {
        Self::new("default", "default", "~/.bittensor/wallets")
    }
    /// Wallet directory name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Selected hotkey file name.
    pub fn hotkey_name(&self) -> &str {
        &self.hotkey
    }
    /// Expanded wallet root directory.
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// This wallet's directory.
    pub fn wallet_dir(&self) -> PathBuf {
        self.path.join(&self.name)
    }
    /// The coldkey's secret-file path.
    pub fn coldkey_path(&self) -> PathBuf {
        self.wallet_dir().join("coldkey")
    }
    /// The coldkey's public-only path.
    pub fn coldkeypub_path(&self) -> PathBuf {
        self.wallet_dir().join("coldkeypub.txt")
    }
    /// The selected hotkey's secret-file path.
    pub fn hotkey_path(&self) -> PathBuf {
        self.wallet_dir().join("hotkeys").join(&self.hotkey)
    }
    /// The selected hotkey's public-only path.
    pub fn hotkeypub_path(&self) -> PathBuf {
        self.wallet_dir()
            .join("hotkeys")
            .join(format!("{}pub.txt", self.hotkey))
    }
    /// Read the selected role's attached public identity and stored scheme.
    pub fn public_info(&self, role: SignerRole) -> Result<PublicKeyInfo, WalletError> {
        match role {
            SignerRole::Coldkey => ColdkeyFile::new(self.coldkey_path()).public_info(),
            SignerRole::Hotkey => HotkeyFile::new(self.hotkey_path()).public_info(),
        }
    }
}
impl KeyView for WalletRef {
    fn hotkey_address(&self) -> Result<AccountId, SignerError> {
        HotkeyFile::new(self.hotkey_path()).hotkey_address()
    }
    fn hotkey_public_key(&self) -> Result<[u8; 32], SignerError> {
        Ok(self.hotkey_address()?.0)
    }
    fn coldkey_address(&self) -> Result<AccountId, SignerError> {
        public_account(&self.coldkeypub_path()).map_err(signer_error)
    }
    fn hotkey_descriptor(&self) -> Option<Vec<u8>> {
        HotkeyFile::new(self.hotkey_path()).hotkey_descriptor()
    }
    fn authority_descriptor(&self, role: SignerRole) -> Option<Vec<u8>> {
        match role {
            SignerRole::Coldkey => ColdkeyFile::new(self.coldkey_path()).authority_descriptor(role),
            SignerRole::Hotkey => HotkeyFile::new(self.hotkey_path()).authority_descriptor(role),
        }
    }
    fn local_descriptor(&self, account: &AccountId) -> Option<Vec<u8>> {
        local_descriptor(self.path(), account)
    }
}

/// Python's `hashed._local_descriptor`: the public descriptor of a key under
/// the wallets directory `root` whose account is `account` and needs
/// registration, from plaintext public companions only (`*/coldkeypub.txt`,
/// `*/hotkeys/*pub.txt`), in sorted order; never a private key or a prompt.
pub fn local_descriptor(root: &std::path::Path, account: &AccountId) -> Option<Vec<u8>> {
    let mut candidates = Vec::new();
    for wallet in sorted_dir(root) {
        candidates.push(wallet.join("coldkeypub.txt"));
        candidates.extend(
            sorted_dir(&wallet.join("hotkeys"))
                .into_iter()
                .filter(|path| {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.ends_with("pub.txt"))
                }),
        );
    }
    candidates.into_iter().find_map(|path| {
        let info = crate::files::public_info(&path).ok()?;
        if info.account != *account || !info.authority?.requires_registration() {
            return None;
        }
        crate::files::public_descriptor(&path).ok().flatten()
    })
}

fn sorted_dir(path: &std::path::Path) -> Vec<PathBuf> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(path)
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .collect()
        })
        .unwrap_or_default();
    entries.sort();
    entries
}
/// A wallet with independent, shared hotkey/coldkey unlock caches.
///
/// Creation and regeneration take an explicit role, recovery source and write
/// options. New recovery phrases return as guarded [`GeneratedKey`] values;
/// the library never prints them. Compose the two role methods to create a
/// coldkey and hotkey; publication of the two keys is not one transaction.
///
/// Python's automatic `save_coldkey_to_env` / `save_hotkey_to_env` flags are
/// not provided here. Password saving is a separate generic [`crate::Keyfile`]
/// operation over a caller-owned [`crate::KeyfileEnvironment`]. It does not
/// implicitly share a new environment overlay with these wallet sources.
#[derive(Clone, Debug)]
pub struct Wallet {
    reference: WalletRef,
    hotkey: HotkeyFile,
    coldkey: ColdkeyFile,
}
impl Wallet {
    /// Construct a wallet without reading, deriving or unlocking any keys.
    pub fn new(
        name: impl Into<String>,
        hotkey: impl Into<String>,
        path: impl Into<PathBuf>,
    ) -> Result<Self, WalletError> {
        Ok(Self::from_reference(WalletRef::new(name, hotkey, path)?))
    }
    /// Bind secret-key sources to a previously resolved public layout.
    pub fn from_reference(reference: WalletRef) -> Self {
        Self {
            hotkey: HotkeyFile::new(reference.hotkey_path()),
            coldkey: ColdkeyFile::new(reference.coldkey_path()),
            reference,
        }
    }
    /// Use Python's default names and wallet root.
    pub fn default_wallet() -> Result<Self, WalletError> {
        Ok(Self::from_reference(WalletRef::default_wallet()?))
    }
    /// Borrow the public-only wallet reference.
    pub fn reference(&self) -> &WalletRef {
        &self.reference
    }
    /// Wallet directory name.
    pub fn name(&self) -> &str {
        self.reference.name()
    }
    /// Borrow the configured coldkey file source.
    pub fn coldkey_file(&self) -> &ColdkeyFile {
        &self.coldkey
    }
    /// Borrow the configured hotkey file source.
    pub fn hotkey_file(&self) -> &HotkeyFile {
        &self.hotkey
    }
    /// Lazily unlock and retain the coldkey with the configured password policy.
    pub async fn unlock_coldkey(&self) -> Result<Arc<dyn Signer>, WalletError> {
        self.coldkey.unlock().await
    }
    /// Lazily load and retain the selected hotkey.
    pub async fn unlock_hotkey(&self) -> Result<Arc<dyn Signer>, WalletError> {
        self.hotkey.unlock().await
    }
    /// Read account and crypto scheme without acquiring a signer.
    pub fn public_info(&self, role: SignerRole) -> Result<PublicKeyInfo, WalletError> {
        self.state(role).public_info()
    }
    /// Return a source that can sign only as a hotkey.
    pub fn hotkey_only(&self) -> HotkeyFile {
        self.hotkey.clone()
    }
    /// Return a source that can sign only as a coldkey.
    pub fn coldkey_only(&self) -> ColdkeyFile {
        self.coldkey.clone()
    }
    /// Configure password resolution for coldkey unlock and encrypted writes.
    ///
    /// Creation and regeneration reuse these sources unless
    /// [`WriteOptions::password`] overrides them. A role write calls the supplied
    /// prompt once; a callback that requires confirmation must implement it.
    /// The CLI installs a confirming callback for writes. Generic
    /// [`crate::Keyfile::set_keypair`] has its own encryption-password policy.
    pub fn with_password_sources(mut self, sources: PasswordSources) -> Self {
        self.coldkey = self.coldkey.with_password_sources(sources);
        self
    }
    /// Configure the selected hotkey's independent unlock/write password policy.
    ///
    /// Encrypted hotkey writes reuse these sources unless an explicit write
    /// password overrides them. Coldkey password files and native password
    /// services are not inherited. Callback confirmation is caller-owned.
    pub fn with_hotkey_password_sources(mut self, sources: PasswordSources) -> Self {
        self.hotkey = self.hotkey.with_password_sources(sources);
        self
    }
    /// Use the wallet password chain when unlocking an encrypted hotkey.
    ///
    /// This opts signing and decryption into [`crate::resolve_wallet_password_for_role`].
    /// Plaintext keys skip resolution. Writes retain the independent hotkey
    /// policy. Reconfiguring the hotkey starts with an empty signer cache.
    pub fn with_hotkey_unlock_sources(mut self, sources: PasswordSources) -> Self {
        self.hotkey = self
            .hotkey
            .with_wallet_unlock(self.reference.coldkey_path(), sources);
        self
    }
    /// Create a new coldkey and return its recovery phrase without printing it.
    pub async fn create_new_coldkey(
        &self,
        n_words: usize,
        crypto: CryptoType,
        options: WriteOptions,
    ) -> Result<GeneratedKey, WalletError> {
        self.create_key(SignerRole::Coldkey, n_words, crypto, options)
            .await
    }
    /// Create a new hotkey and its public companion without printing secrets.
    pub async fn create_new_hotkey(
        &self,
        n_words: usize,
        crypto: CryptoType,
        options: WriteOptions,
    ) -> Result<GeneratedKey, WalletError> {
        self.create_key(SignerRole::Hotkey, n_words, crypto, options)
            .await
    }
    async fn create_key(
        &self,
        role: SignerRole,
        n_words: usize,
        crypto: CryptoType,
        options: WriteOptions,
    ) -> Result<GeneratedKey, WalletError> {
        self.create_key_as(role, Some(n_words), KeyScheme::Classical(crypto), options)
            .await
    }
    /// Create a new coldkey of any scheme, hashed and post-quantum included
    /// (D-150). `n_words` defaults to 12, or 24 for post-quantum schemes,
    /// which require a fresh 24-word phrase (Python v488).
    pub async fn create_new_coldkey_as(
        &self,
        n_words: Option<usize>,
        scheme: KeyScheme,
        options: WriteOptions,
    ) -> Result<GeneratedKey, WalletError> {
        self.create_key_as(SignerRole::Coldkey, n_words, scheme, options)
            .await
    }
    /// [`Self::create_new_coldkey_as`] for the hotkey.
    pub async fn create_new_hotkey_as(
        &self,
        n_words: Option<usize>,
        scheme: KeyScheme,
        options: WriteOptions,
    ) -> Result<GeneratedKey, WalletError> {
        self.create_key_as(SignerRole::Hotkey, n_words, scheme, options)
            .await
    }
    async fn create_key_as(
        &self,
        role: SignerRole,
        n_words: Option<usize>,
        scheme: KeyScheme,
        options: WriteOptions,
    ) -> Result<GeneratedKey, WalletError> {
        let words = scheme.mnemonic_words(n_words)?;
        let code = scheme.code();
        let (keypair, mnemonic) = rtao_core::offload(move || {
            let mnemonic = SecretString::new(Keypair::generate_mnemonic(words)?);
            let keypair = Keypair::from_mnemonic(mnemonic.expose_secret(), code, None)
                .map_err(|error| redacted_derivation_error(error, SecretInput::Mnemonic))?;
            Ok::<_, WalletError>((keypair, mnemonic))
        })
        .await
        .map_err(|_| WalletError::Blocking("key creation task failed".into()))??;
        let account = self.state(role).store(keypair, options).await?;
        Ok(GeneratedKey {
            mnemonic,
            account,
            crypto: scheme.crypto_type(),
            scheme,
        })
    }
    pub(crate) fn state(&self, role: SignerRole) -> &crate::files::FileState {
        match role {
            SignerRole::Coldkey => &self.coldkey.0,
            SignerRole::Hotkey => &self.hotkey.0,
        }
    }
    /// Regenerate a coldkey using the core's exact key derivation rules.
    pub async fn regenerate_coldkey(
        &self,
        source: RegenerateFrom,
        crypto: CryptoType,
        options: WriteOptions,
    ) -> Result<AccountId, WalletError> {
        self.regenerate(SignerRole::Coldkey, source, crypto, options)
            .await
    }
    /// Regenerate a hotkey using the core's exact key derivation rules.
    pub async fn regenerate_hotkey(
        &self,
        source: RegenerateFrom,
        crypto: CryptoType,
        options: WriteOptions,
    ) -> Result<AccountId, WalletError> {
        self.regenerate(SignerRole::Hotkey, source, crypto, options)
            .await
    }
    async fn regenerate(
        &self,
        role: SignerRole,
        source: RegenerateFrom,
        crypto: CryptoType,
        options: WriteOptions,
    ) -> Result<AccountId, WalletError> {
        self.regenerate_as(role, source, KeyScheme::Classical(crypto), options)
            .await
    }
    /// Regenerate a coldkey of any scheme (D-150).
    pub async fn regenerate_coldkey_as(
        &self,
        source: RegenerateFrom,
        scheme: KeyScheme,
        options: WriteOptions,
    ) -> Result<AccountId, WalletError> {
        self.regenerate_as(SignerRole::Coldkey, source, scheme, options)
            .await
    }
    /// Regenerate a hotkey of any scheme (D-150).
    pub async fn regenerate_hotkey_as(
        &self,
        source: RegenerateFrom,
        scheme: KeyScheme,
        options: WriteOptions,
    ) -> Result<AccountId, WalletError> {
        self.regenerate_as(SignerRole::Hotkey, source, scheme, options)
            .await
    }
    async fn regenerate_as(
        &self,
        role: SignerRole,
        source: RegenerateFrom,
        scheme: KeyScheme,
        options: WriteOptions,
    ) -> Result<AccountId, WalletError> {
        let code = scheme.code();
        let keypair = rtao_core::offload(move || source.derive(code))
            .await
            .map_err(|_| WalletError::Blocking("key derivation task failed".into()))??;
        self.state(role).store(keypair, options).await
    }
    /// Create or replace only the coldkey public companion, without secrets.
    pub async fn regenerate_coldkeypub(
        &self,
        account: AccountId,
        crypto: CryptoType,
        overwrite: Overwrite,
    ) -> Result<(), WalletError> {
        self.regenerate_public(self.reference.coldkeypub_path(), account, crypto, overwrite)
            .await
    }
    /// Create or replace only the hotkey public companion, without secrets.
    pub async fn regenerate_hotkeypub(
        &self,
        account: AccountId,
        crypto: CryptoType,
        overwrite: Overwrite,
    ) -> Result<(), WalletError> {
        self.regenerate_public(self.reference.hotkeypub_path(), account, crypto, overwrite)
            .await
    }
    /// Python `_restore_public_key` for a hashed or post-quantum key: create
    /// or replace the coldkey public companion from its complete receiving
    /// address (the descriptor it carries), never from a bare account.
    pub async fn regenerate_coldkeypub_receiving(
        &self,
        address: &str,
        overwrite: Overwrite,
    ) -> Result<AccountId, WalletError> {
        self.regenerate_public_receiving(self.reference.coldkeypub_path(), address, overwrite)
            .await
    }
    /// [`Self::regenerate_coldkeypub_receiving`] for the hotkey companion.
    pub async fn regenerate_hotkeypub_receiving(
        &self,
        address: &str,
        overwrite: Overwrite,
    ) -> Result<AccountId, WalletError> {
        self.regenerate_public_receiving(self.reference.hotkeypub_path(), address, overwrite)
            .await
    }
    async fn regenerate_public_receiving(
        &self,
        path: PathBuf,
        address: &str,
        overwrite: Overwrite,
    ) -> Result<AccountId, WalletError> {
        let recipient = rtao_primitives::receiving::parse_recipient(address)?;
        let descriptor = recipient.descriptor.ok_or_else(|| {
            WalletError::Core(rtao_core::CoreError::Crypto(
                "hashed watch-only recovery requires the complete receiving address; copy it from `rtao wallet show`".into(),
            ))
        })?;
        let account = recipient.account;
        rtao_core::offload(move || {
            let keypair = Keypair::from_hashed_descriptor(&descriptor, 42)?;
            let bytes = rtao_core::keyfile_json::serialized_keypair_to_keyfile_data(&keypair)?;
            atomic_write_locked(&path, &bytes, overwrite)
        })
        .await
        .map_err(|error| WalletError::Blocking(error.to_string()))??;
        Ok(account)
    }
    async fn regenerate_public(
        &self,
        path: PathBuf,
        account: AccountId,
        crypto: CryptoType,
        overwrite: Overwrite,
    ) -> Result<(), WalletError> {
        rtao_core::offload(move || {
            let keypair = Keypair::new(None, Some(&account.0), u8::from(crypto), 42)?;
            let bytes = rtao_core::keyfile_json::serialized_keypair_to_keyfile_data(&keypair)?;
            atomic_write_locked(&path, &bytes, overwrite)
        })
        .await
        .map_err(|error| WalletError::Blocking(error.to_string()))?
    }
}
impl KeyView for Wallet {
    fn hotkey_address(&self) -> Result<AccountId, SignerError> {
        self.hotkey.hotkey_address()
    }
    fn hotkey_public_key(&self) -> Result<[u8; 32], SignerError> {
        self.hotkey.hotkey_public_key()
    }
    fn coldkey_address(&self) -> Result<AccountId, SignerError> {
        self.coldkey.coldkey_address()
    }
    fn hotkey_descriptor(&self) -> Option<Vec<u8>> {
        self.hotkey.hotkey_descriptor()
    }
    fn authority_descriptor(&self, role: SignerRole) -> Option<Vec<u8>> {
        match role {
            SignerRole::Coldkey => self.coldkey.authority_descriptor(role),
            SignerRole::Hotkey => self.hotkey.authority_descriptor(role),
        }
    }
    fn local_descriptor(&self, account: &AccountId) -> Option<Vec<u8>> {
        local_descriptor(self.reference.path(), account)
    }
}
impl KeySource<Coldkey> for Wallet {
    fn address(&self) -> Result<AccountId, SignerError> {
        self.coldkey_address()
    }
    async fn signer(&self) -> Result<Arc<dyn Signer>, SignerError> {
        self.coldkey.unlock().await.map_err(signer_error)
    }
}
impl KeySource<Hotkey> for Wallet {
    fn address(&self) -> Result<AccountId, SignerError> {
        self.hotkey_address()
    }
    async fn signer(&self) -> Result<Arc<dyn Signer>, SignerError> {
        self.hotkey.unlock().await.map_err(signer_error)
    }
}
impl DynKeySource for Wallet {
    fn signer_for<'a>(
        &'a self,
        role: SignerRole,
    ) -> BoxFuture<'a, Result<Arc<dyn Signer>, SignerError>> {
        Box::pin(async move { self.state(role).unlock().await.map_err(signer_error) })
    }
}
/// A new key's recovery material; Debug output always redacts the mnemonic.
#[derive(Debug)]
pub struct GeneratedKey {
    /// BIP39 recovery phrase, zeroized on drop.
    pub mnemonic: SecretString,
    /// Created account's public identity.
    pub account: AccountId,
    /// Signature algorithm (the nominal Sr25519 for a hashed or
    /// post-quantum key; see `scheme`).
    pub crypto: CryptoType,
    /// The key's scheme, hashed and post-quantum included (D-150).
    pub scheme: KeyScheme,
}

/// A wallet key's signing scheme: classical Ed25519/Sr25519, or a hashed or
/// post-quantum scheme whose key signs authorization proofs (D-150).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyScheme {
    /// Ed25519 or Sr25519.
    Classical(CryptoType),
    /// A hashed or post-quantum scheme.
    Authority(rtao_primitives::AuthorityType),
}

impl KeyScheme {
    /// The core crypto code.
    pub fn code(self) -> u8 {
        match self {
            Self::Classical(crypto) => u8::from(crypto),
            Self::Authority(kind) => kind.code(),
        }
    }
    /// The scheme for a core crypto code.
    pub fn from_code(code: u8) -> Result<Self, WalletError> {
        if let Ok(kind) = rtao_primitives::AuthorityType::try_from(code) {
            return Ok(Self::Authority(kind));
        }
        CryptoType::try_from(code)
            .map(Self::Classical)
            .map_err(|_| {
                WalletError::Core(rtao_core::CoreError::Crypto(format!(
                    "unsupported wallet crypto type {code}"
                )))
            })
    }
    /// Python `account_crypto_type`: compose a signing scheme with an account
    /// type (`standard` or `hashed`; `None` keeps the scheme as given).
    pub fn with_account_type(code: u8, account_type: Option<&str>) -> Result<Self, WalletError> {
        Self::from_code(rtao_core::keys::account_crypto_type(code, account_type)?)
    }
    /// The nominal classical type: the type itself, or Sr25519 for an
    /// authority scheme.
    pub fn crypto_type(self) -> CryptoType {
        match self {
            Self::Classical(crypto) => crypto,
            Self::Authority(_) => CryptoType::Sr25519,
        }
    }
    /// The recovery phrase length: `requested`, or 12 (24 for a post-quantum
    /// scheme, which refuses any other length).
    pub fn mnemonic_words(self, requested: Option<usize>) -> Result<usize, WalletError> {
        let post_quantum = matches!(self, Self::Authority(kind) if kind.is_post_quantum());
        let words = requested.unwrap_or(if post_quantum { 24 } else { 12 });
        if post_quantum && words != 24 {
            return Err(WalletError::Core(rtao_core::CoreError::Crypto(
                "post-quantum wallets require a fresh 24-word mnemonic".into(),
            )));
        }
        Ok(words)
    }
}
/// An explicit recovery source; no source is printed or logged.
pub enum RegenerateFrom {
    /// A BIP39 phrase.
    Mnemonic(SecretString),
    /// Raw secret seed bytes.
    Seed(Zeroizing<Vec<u8>>),
    /// A Substrate secret URI, including dev URIs.
    Uri(SecretString),
    /// The core's hexadecimal private-key representation.
    PrivateKey(SecretString),
    /// A password-protected Polkadot-JS JSON export, requiring `encrypted`.
    EncryptedJson {
        /// The encrypted JSON export; zeroized on drop.
        json: SecretString,
        /// Its import passphrase; zeroized on drop.
        passphrase: SecretString,
    },
}
impl fmt::Debug for RegenerateFrom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RegenerateFrom([REDACTED])")
    }
}
impl RegenerateFrom {
    fn derive(self, crypto: u8) -> Result<Keypair, WalletError> {
        Ok(match self {
            Self::Mnemonic(secret) => Keypair::from_mnemonic(secret.expose_secret(), crypto, None)
                .map_err(|error| redacted_derivation_error(error, SecretInput::Mnemonic))?,
            Self::Seed(secret) => Keypair::from_seed(&secret, crypto)
                .map_err(|error| redacted_derivation_error(error, SecretInput::Seed))?,
            Self::Uri(secret) => Keypair::from_uri(secret.expose_secret(), crypto)
                .map_err(|error| redacted_derivation_error(error, SecretInput::Uri))?,
            Self::PrivateKey(secret) => {
                Keypair::from_private_key(secret.expose_secret(), crypto)
                    .map_err(|error| redacted_derivation_error(error, SecretInput::PrivateKey))?
            }
            Self::EncryptedJson { json, passphrase } => {
                if json.expose_secret().is_empty() {
                    return Err(WalletError::InvalidName(
                        "encrypted JSON coldkey data is empty".into(),
                    ));
                }
                if passphrase.expose_secret().is_empty() {
                    return Err(WalletError::PasswordRequired);
                }
                #[cfg(feature = "encrypted")]
                {
                    Keypair::from_encrypted_json(json.expose_secret(), passphrase.expose_secret())
                        .map_err(|error| redacted_derivation_error(error, SecretInput::EncryptedJson))?
                }
                #[cfg(not(feature = "encrypted"))]
                {
                    return Err(WalletError::FeatureRequired("encrypted"));
                }
            }
        })
    }
}
