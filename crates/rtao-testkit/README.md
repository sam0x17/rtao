# rtao-testkit

[![crates.io](https://img.shields.io/crates/v/rtao-testkit.svg)](https://crates.io/crates/rtao-testkit)
[![docs.rs](https://img.shields.io/docsrs/rtao-testkit)](https://docs.rs/rtao-testkit)
[![license](https://img.shields.io/crates/l/rtao-testkit.svg)](https://github.com/sam0x17/rtao/blob/main/NOTICE)

Fixtures and fake transports for client tests.

`FakeState` stores encoded chain state. `FakeNode` serves that state through
real loopback WebSocket connections with scripted replies, notifications and
transport faults. `FakeChain` implements the direct RPC adapter over the same
state without a socket. `Reply`, `SubmitScript` and `SubscriptionScript`
configure finite responses.

`fixtures` loads pinned golden vectors and metadata corpora. `RecordingView`
records descriptor observations for read coverage and pinned-block assertions.

The crate has no default features.

| Feature | Effect |
| --- | --- |
| `core-policy` | Reexports the upstream synchronous client and transaction APIs for constructor differential tests. |
| `docker` | Adds the retained `Localnet` and `Scenario` infrastructure. |
| `interop` | Enables `docker` for the retained interoperability test target. |
| `core-oracle` | Combines `docker` and `core-policy` for the retained core comparison target. |
| `ledger-emu` | Adds injected APDU replay channels and the upstream Ledger implementation. Scripted replies do not establish device or emulator acceptance. |
| `rpc-rate-limit` | Enables `rtao-jsonrpc/rate-limit`. |
| `rpc-metrics` | Enables `rtao-jsonrpc/metrics`. |

Enabling a feature does not start a node, container or device.

### Localnet runtime check

Set `LOCALNET_EXPECTED_RUNTIME` to the Wasm file whose bytes you expect
in chain storage. When the path is nonempty, the Docker harness reads
the file and compares its BLAKE2b-256 digest with the node's `:code`
hash before setup. This also applies to a reused loopback endpoint.
A read error or mismatch stops setup. Leave the variable unset to run
against the runtime supplied by the selected image.
