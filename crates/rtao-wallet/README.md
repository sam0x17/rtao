# rtao-wallet

[![crates.io](https://img.shields.io/crates/v/rtao-wallet.svg)](https://crates.io/crates/rtao-wallet)
[![docs.rs](https://img.shields.io/docsrs/rtao-wallet)](https://docs.rs/rtao-wallet)
[![license](https://img.shields.io/crates/l/rtao-wallet.svg)](https://github.com/sam0x17/rtao/blob/main/NOTICE)

Btcli-compatible wallet paths, keyfiles and explicit password resolution.

`WalletRef` exposes wallet paths and public identities. `Wallet` adds key
creation, regeneration and role-specific unlocking. `ColdkeyFile` and
`HotkeyFile` can supply a single signing role; `Keyfile` handles an arbitrary
keyfile path. Creating a wallet handle does not unlock its keys.

Writes require an explicit overwrite decision and use atomic replacement.
Secret files have owner-only permissions on Unix. Public views read public
fields without decrypting an encrypted keyfile. Asynchronous unlocking and
key writes move blocking work onto the worker pool.

`PasswordSources` controls wallet password precedence: explicit input, wallet
and keyfile environment variables, a password file, then enabled native
providers and prompt callbacks. `KeyPasswordSources` gives generic keyfiles
their separate explicit/environment/prompt contract. Prompting is disabled
by default; applications supply any prompt or native password provider.

The CLI uses the wallet password sources for encrypted hotkey signing
and decryption. Library callers can opt in with
`Wallet::with_hotkey_unlock_sources`. After the explicit password and
`BT_WALLET_PASSWORD`, the resolver checks the selected hotkey’s encoded
variable, then the coldkey’s encoded variable, before trying the password
file or native providers. A wrong password stops the attempt. Plaintext
keys skip password lookup. Hotkey writes and standalone hotkey files
retain their independent password policy.

## Features

The crate has no default features. `encrypted` enables the pinned core's
encrypted-keyfile support and the `EncryptedMessage`/`encrypt_message` API.
`keychain`, `keyring` and `prompt` are declared integration flags; applications
still supply their providers and callbacks explicitly.

Native signing uses `rtao-signer`. The pinned core's opaque Ed25519 signing
object has no guaranteed final-drop erasure; the signer documentation records
that limit.
