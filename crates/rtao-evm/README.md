# rtao-evm

[![crates.io](https://img.shields.io/crates/v/rtao-evm.svg)](https://crates.io/crates/rtao-evm)
[![docs.rs](https://img.shields.io/docsrs/rtao-evm)](https://docs.rs/rtao-evm)
[![license](https://img.shields.io/crates/l/rtao-evm.svg)](https://github.com/sam0x17/rtao/blob/main/NOTICE)

Ethereum wallet, transaction and precompile helpers for Bittensor.

`EvmRpc` provides bounded HTTP JSON-RPC calls, transaction submission and
receipt waits. `RpcOptions` controls request and response limits.
`prepare_transaction` produces an `EvmTxPreview`; signing and submission are
explicit operations. `ContractArtifact` loads user contract ABI/bytecode,
while the pinned precompile catalog supplies known addresses and ABI helpers.

Use `transfer_call` before reviewing a TAO transfer. A 40-digit hex address
with or without a `0x` or `0X` prefix receives the value directly with empty
calldata. An SS58 address routes through the balance-transfer precompile.
The helper returns the destination and calldata for `prepare_transaction`.
It performs no network requests and accepts no raw 32-byte hex public keys.

EVM keys use a separate signing domain from native coldkeys and hotkeys.
`create_evm_key`, `import_evm_key` and `unlock_evm_key` use encrypted Ethereum
keystore V3 files under a wallet's `evmkeys` directory. Password resolution is
supplied through `PasswordResolver`. Native account/address mappings and
hotkey association proofs are separate helpers.

Ethereum RPC amounts use `U256` wei. `balance_to_wei` and `wei_to_balance`
convert through the SDK's checked native u64 rao model. Wei conversion
truncates sub-rao dust and checks the range; native-to-wei conversion refuses
subnet alpha balances.

This crate has no optional Cargo features. Network requests and keyfile
operations occur through explicit APIs; importing the crate starts no service.
