# Upstream pin log

This log records changes to `upstream.toml` in this repository. The core pin
selects the reused Rust implementation; the parity pin selects the source
behavior and catalogs being reconciled. A pin records input identity. It does
not establish successful execution against that runtime.

## 2026-10-15: initial v478 checkpoint

Repository commit `3fec0bb` first records the pins in `upstream.toml`:

| Input | Recorded identity |
|---|---|
| Upstream repository | `https://github.com/RaoFoundation/subtensor.git` |
| Core tag and commit | `v478`, `850f2755bb05a3851f948489f0ab27b0645cebce` |
| Parity tag and commit | `v478`, `850f2755bb05a3851f948489f0ab27b0645cebce` |
| Parity runtime and Python package | Spec `478`, `11.3.1.dev0` |
| Core toolchain | Rust `1.89` |

The checkpoint retains artifact hashes, the watched source listing, network
identities, metadata inputs and localnet image identities. Localnet pins
describe optional integration inputs; they do not require a node for client
development. The imported upstream golden and shape corpus contain spec 461
recordings, so their replay evidence remains separate from the current runtime
pin.

This is the first recorded pin state, with no earlier repository pin to compare.
There is no pin-bump porting report or independent Python oracle output diff
for this entry. Source reconciliation and subsequent test results are tracked
separately in the [parity records](parity.md) and hosted CI.

## 2026-10-15: reviewed Ledger core patch

Repository commit `e39632d` adds `[core.patch]` while leaving the core and parity
pins at v478. It selects patch revision
`eafe84e8a97376e7902118ebb204b9c53e3df55e` from
`sam0x17/subtensor`, based on
`850f2755bb05a3851f948489f0ab27b0645cebce`.

The patch is associated with
[RaoFoundation/subtensor#3242](https://github.com/RaoFoundation/subtensor/pull/3242).
Its recorded scope is three core signer files: `signers/mod.rs`,
`signers/ledger.rs` and `signers/hid.rs`. The pinned probes name
`bittensor_core::signers::ApduTransport` and
`bittensor_core::signers::ledger::LedgerDevice::with_transport`. The
review base, revision and diff SHA-256 in `upstream.toml` bind that scope to the
reviewed patch.

This patch adoption is not a parity pin bump. The pin change contains no
independent Python oracle output diff, and it supplies no physical Ledger
execution evidence. See the [Ledger guide](ledger.md) for the distinction
between replay, injected transport and device coverage.

## 2026-10-18: parity moves to unreleased spec 481

The parity pin moves from `v478` (`850f2755bb05a3851f948489f0ab27b0645cebce`)
to spec 481 at commit `6a972693ae9580541225bd37696ac2fee26b8ae9`, the head of
upstream's `testnet` branch, which tracks the testnet runtime (`main` and
`devnet` are at the same commit). Testnet finalizes spec 481 and Finney spec
479; upstream has published no release after v478, so the pin is recorded with
`release = "unreleased"`, `source_branch = "testnet"` and `network = "testnet"`.
`pin --check` verifies that the commit is still on `testnet`, declares spec 481
in its runtime source and that no release has since tagged `v481` elsewhere;
re-pin with `--parity v481` once upstream publishes it, or with
`--parity branch:testnet` to follow a newer testnet runtime. Code-generation metadata is the testnet 481 runtime
(`vendor/metadata/testnet/481.*`), and the pinned localnet image is
`sha-6a972693…`, built from that commit.

| Input | Recorded identity |
|---|---|
| Parity tag and commit | `v481` (unreleased), `6a972693ae9580541225bd37696ac2fee26b8ae9` |
| Parity runtime and Python package | Spec `481`, `11.3.1.dev0` |
| Core tag, commit and patch | unchanged: `v478`, `850f2755…`, patch `626f2a4f…` |

`bittensor-core` is unchanged between the two commits, so the core pin and
its reviewed patch stay at v478. The Python SDK adds the per-subnet emission
weight vector (`set_subnet_emission_weights`, the `subnet_emission_weights`
read and `subnets emission` commands), the `set_reject_staking_hotkey_growth`
account flag and the derived `owner_emission`, `validator_emission` and
`miner_emission` hyperparameters, and makes `owner_cut_enabled` read-only.
rtao ports them in `rtao-primitives::emission_weights`, `rtao-reads`,
`rtao-intents` and `rtao-cli`; the catalogs grow to 85 intents, 103 reads and
404 chain errors.

Validation for this pin: hosted pr-gates pass; the full pin-pipeline e2e
stage passes locally against the pinned localnet on fast and slow blocks
(21/21 each, including the new emission-weights scenario 18) and its
core-oracle tests; scenario 8 upgrades a live v478 chain to the 481 runtime
mid-session; and the subnet template passes its compose-localnet check. Live
CLI use on fast localnets found and fixed three client problems recorded in
[deliberate differences](divergences.md) D-077 (shield key freshness,
finality headroom and re-sealing a proven-dropped inner) and a testkit bug
where concurrent localnets peered across the shared Docker bridge. No
independent Python oracle output diff was produced for this change, and no
validated compatibility range is recorded yet.

## 2026-10-18: parity returns to spec 479, the runtime Finney runs

Policy: rtao's parity pin tracks the runtime mainnet (Finney) currently
finalizes, not upstream's newest testnet runtime. Finney finalizes spec 479
while testnet runs 481, so the parity pin moves back from spec 481
(`6a972693ae9580541225bd37696ac2fee26b8ae9`) to spec 479 at
`f4786f9087cac84cfab37cbdf1e01c399042653a`, upstream `main`'s merge of
`release-479`. Upstream has published no v479 release; the pin source is
`branch:main@f4786f9`, recorded with `release = "unreleased"`,
`source_branch = "main"` and `network = "finney"`. Code-generation metadata
is Finney's 479 runtime (`vendor/metadata/finney/479.*`) and the pinned
localnet image is `sha-f4786f9…`
(`sha256:930484f0fadefc1912929a32786dded9420b85ca47949e748dcd002821217717`).

| Input | Recorded identity |
|---|---|
| Parity tag and commit | `v479` (unreleased), `f4786f9087cac84cfab37cbdf1e01c399042653a` |
| Parity runtime and Python package | Spec `479`, `11.3.1.dev0` |
| Core tag, commit and patch | unchanged: `v478`, `850f2755…`, patch `626f2a4f…` |

Spec 479 adds the `set_reject_staking_hotkey_growth` account flag (kept as
the `SetRejectStakingHotkeyGrowth` intent), the
`AccountRejectsStakingHotkeyGrowth` and `EVM.AuthorizationListTooLarge`
errors, the `HotkeySwapBasketCredits` and `EVM.AccountNonces` storage, its
events and the stakingV2 setter, and makes `set_auto_stake` add the
destination hotkey to the coldkey's staking list. The catalogs are 84
intents, 102 reads and 392 chain errors. The spec 480/481 emission weight
vector is not on Finney, so its port (the `rtao-primitives` rules, the
`subnet_emission_weights` read, `SetSubnetEmissionWeights`, `subnets
emission`, the derived emission hyperparameters, read-only
`owner_cut_enabled`, plan previews and e2e scenario 18) is parked in commit
`b6efa92` ("Park the spec 480/481 emission weights port until mainnet runs
it"). When Finney upgrades to a runtime that carries it, re-pin and
`git revert` that commit to restore the port. The shield fixes (D-077),
per-localnet Docker networks, e2e harness fixes, compatibility validation
lanes and pin tooling from the 481 work are runtime-independent and stay.

The attested spec 481 compatibility validation (run 39141096815) no longer
matches the inputs, so its ledger and reports are removed and no validated
range is recorded. `mainnet-watch` now compares Finney's finalized runtime
with this pin every hour and opens an issue when they differ.

Local validation for this pin: extract, regen, probe-pin, compat and strict
parity checks pass; formatting, all-feature Clippy and the workspace tests
(3399 passed) pass; and the compat lane script passes against the pinned
sha-f4786f9 localnet on fast blocks (19/19 e2e scenarios, scenario 8's live
runtime upgrade and both core-oracle tests). Hosted pr-gates and attested
validation lanes have not yet run for this pin, and no independent Python
oracle output diff was produced.

## 2026-10-19: Finney upgrades to spec 481; parity pins release v481

Finney enacted spec 481 (`:code` `0x5fb504c1…`), and upstream published
release `v481` at `6a972693ae9580541225bd37696ac2fee26b8ae9`, the same commit
the parked 481 port was built from. Following the mainnet policy, the pin
moves from spec 479 to the published release (`--parity v481`, recorded with
`network = "finney"`). Code-generation metadata is Finney's 481 runtime
(`vendor/metadata/finney/481.*`, byte-identical to the earlier testnet 481
capture) and the pinned localnet image is `v481`
(`sha256:c2eb81b1a39d89ad7bcca5e36a3e7f39f589a6fa422be66d5d03b59a8584957e`).
Finney's 477, 478 and 479 metadata rows stay in the immutable index.

| Input | Recorded identity |
|---|---|
| Parity tag and commit | `v481` (published), `6a972693ae9580541225bd37696ac2fee26b8ae9` |
| Parity runtime and Python package | Spec `481`, `11.3.1.dev0` |
| Core tag, commit and patch | unchanged: `v478`, `850f2755…`, patch `626f2a4f…` |

The move back to 479 is reverted as a series rather than re-ported: commit
`b6efa92` is reverted to restore the emission-weights port, and the 479
regeneration, validation and book commits are reverted to restore the 481
generated surfaces, parity rows and e2e scenario 18. Upstream sources and
generated code are identical to the earlier 481 pin; only the pin's release
status, network and metadata provenance differ. The catalogs are 85 intents,
103 reads and 404 chain errors again. The testnet-era 481 validation covered
different pin inputs, so its ledger is removed until hosted lanes attest the
new inputs.

Local validation for this pin: extract, regen, compat and strict parity
checks pass; all-feature Clippy and the workspace tests pass (apart from the
localnet-only e2e and core-oracle targets, run below, and the hosted-only
xtask fixture); and the compat lane script passes against the pinned v481
localnet on fast blocks (20/20 e2e scenarios including scenario 18's emission
weights, scenario 8's live runtime upgrade, and both core-oracle tests).
Hosted validation run 39328208457 attests drift, e2e and interop for the
pinned, testnet, devnet and main lanes, and its reports are adopted as the
validated spec range 481-481.

## 2026-10-22: v482 candidate inputs; validation pending

The candidate parity pin moves from published v481 (`6a972693…`) to published
v482 (`8cf229f8ef969389d054a4c161b53ffd164a041f`). The core remains at v478
with patch `626f2a4f…`. Finney's v482 V15/V16 metadata is retained alongside
the previous rows, and the pinned localnet image is
`sha256:6fa0bccdd855b5abd81aa3d08f425b3c4593590104adc7f180959d1657ccebc8`.

The interrupted candidate already contains the generated surface and client
ports for coldkey-swap V2 and destination-reservation release, recovery-lock
reads, Validate/Weights hotkey proxies, fees on included failed receipts and
preserving omitted subnet-identity fields. Its catalogs contain 86 intents,
103 reads and 406 chain errors. These candidate changes still require final
source reconciliation and independent review; this entry does not certify
the entire port.

A bounded offline continuation refreshes probe pins and compatibility metadata
from the existing input files. Build-weight dependency graphs are remeasured
from a clean committed candidate without building or executing a Mac binary.
The regenerated compatibility record has no validated runtime range, runtime
rows or reports: downloaded metadata does not attest execution. The old v481
compatibility record cannot supply a v482 metadata row or validation claim.

Local development checks pass for all 43 pruning tests, the three runtime
compatibility tests, scoped strict pruning Clippy, extraction, regeneration,
probe-pin checking and compatibility-output checking. The signing-cancellation
fixture now enters the real fixture signer with its recovery journal before
advancing virtual time to the deadline; it asserts a timeout, retained journal
and zero broadcasts rather than racing a 100 ms preparation budget.

The offline porting report identifies 30 changed watched files and the added
release-reservation intent. It does not establish unchanged extraction or an
authenticated oracle comparison, and no rows were automatically reconciled.
Strict parity still fails on old source/tag reconciliation, producer provenance
and the stale matrix. Final row/export review, matrix regeneration, broader
validation and hosted compatibility adoption remain outstanding. No new
localnet, public-chain probe, oracle campaign or hosted CI run is recorded here.

## 2026-10-22: bounded v482 source identity reconciliation

The follow-up to `69ba38d` records exact source evidence for all 362 watched
paths: 332 retain their Git blobs and 30 have explicit changed-path mapping
decisions. The comparison authenticates the cached upstream v481/v482 trees,
all 388 pinned artifacts, retained metadata and normal producer inputs. It
does not carry forward an unchanged-extraction assertion from the pin report.

Seventy-two unchanged sources have equal recorded extraction fragments; four
need narrower comparisons for source offsets, separately named provenance or
the added release intent's inherited defaults. The remaining 256 have no
such projection and carry only exact unchanged source evidence plus their
normal checks. Whole extraction outputs remain different. See the
[source reconciliation record](../../docs/compat/v482-source-reconciliation.md)
and `parity/v482-{sources,decisions}.json` for the precise scope.

The Null scheduler ordering remains runtime-owned, outside the unchanged
client timing projection. V2 coldkey commitment prose and the core e2e
fixture differ; the client submits the cleartext account without computing
that runtime commitment. Independent semantic review of the inherited
production port remains **OPEN**, including dynamic proxy signers, recovery
reads, failed receipt fields and omitted identity fields. No runtime range,
attested runtime row, oracle execution or milestone acceptance is added.

Normal offline source reconciliation, matrix generation and strict parity now
pass, including normal extraction, catalog and metadata-generation guards.
Guard logic is unchanged. Probe-pin and compatibility-output checks pass as
well. These local source checks leave runtime range null and the attested
runtime catalog empty;
they are not hosted CI or semantic approval of the port.

## 2026-10-29: finalized v486 runtime and Python parity

Advance parity v484 (`5749dbfbe4a78ccd3938d46ffae45e059488feb7`) to the final
[v486 release](https://github.com/RaoFoundation/subtensor/releases/tag/v486)
(`72323e13249c9e25c7e792a2b3c08502c84651d5`), a deployed-runtime publication
without an upgrade manifest. Finalized Finney block 9,393,482,
`0xf8bea834abdd103986b19ee128522de4c3a7fb6358eb03f32b3360552a48642b`, reports
spec 486 and code `0x49781ac4cfda0ac6cf6e53cfceea7c728394d9c28da7881f47e3fbfbc239800f`,
matching the release wasm and its deployment record; testnet runs the same code.
`xtask pin` now proves such releases from `deployment.json`. Core v478 and its
patch remain.

The metadata drift is surface-unchanged (System.Version only). Import 390
artifacts, regenerate 86 intents and 105 reads, and reconcile 364 watched
sources: 363 unchanged, and `upgrade_helpers.py` adds `CONST_RANDOM_SEED` to the
srtool reproduce recipe (ported, tested). See the
[upgrade record](../../docs/compat/v486-upgrade.md). No hosted CI, oracle
comparison, localnet e2e or image execution; the validated range stays null.

## 2026-10-25: finalized v484 runtime and Python parity

Advance parity v482 (`8cf229f8ef969389d054a4c161b53ffd164a041f`) to the final
[v484 release](https://github.com/RaoFoundation/subtensor/releases/tag/v484)
(`5749dbfbe4a78ccd3938d46ffae45e059488feb7`). Finalized Finney block 9,364,341,
`0x0c856f3c0a470a23703858e652949a726369549288f5b1b1917897084d77e7a7`, reports
spec 484 and code `0x23041f50d3529b359e9be3b90f3ca40474678e834e97f49fb401d0c691097760`,
matching the downloaded release WASM. The registry-authenticated v484 localnet
image digest is `sha256:6cdbb3daa48256895d5b9c2486a9d7b85c3d42f662d6adcd242a10ba149d3b35`;
its config revision matches the release commit. The image was not executed.
Core v478 (`850f2755bb05a3851f948489f0ab27b0645cebce`) and existing patch
`5f2477f5290f5f4cb467524754cc025626b52974` remain: the fingerprint is unchanged.

Import 390 artifacts, extract and regenerate 86 intents/105 reads, and port
lifecycle/reportability, stake joins, CLI payout notes, response-owned metagraph
symbols, the 130-unit root-claim envelope and liquid-alpha consensus ABI.
The source report reconciles 364 watched files: 334 identical, 28 modified and
two added. Per-file native decisions and diff identities are explicit; identical
source does not establish an empty behavioral or extraction diff. Existing
recovery/journal behavior is preserved.

Use supported scratch candidate preparation and an explicit source-only pin
check; full verification retains hosted patched/unpatched API probes. The
[upgrade record](../../docs/compat/v484-upgrade.md), provenance and local
validation inventory separate verified inputs and scoped development results
from unavailable execution evidence. No hosted CI was invoked; no oracle
comparison, localnet e2e, image execution or runtime range is certified.
The oracle remains optional-unverified, with a null validated range and empty
runtime attestations. No upstream filing, publication or push accompanies this
local candidate.

## 2026-11-07: finalized v488 runtime, core held at v478

Advance parity v486 (`72323e13249c9e25c7e792a2b3c08502c84651d5`) to the final
[v488 release](https://github.com/RaoFoundation/subtensor/releases/tag/v488)
(`b6a81d144078eac18bd25c3af7cb31579bb670f3`), which contains release 487.
Finney finalized spec 488 at block 9,442,816; the pin records finalized head
`0x0cb6e583fc4bf8c0c7ed52543a35bcd65f66db0477f0b51a52cfd7aa6cb05fbc` with code
`0x3147daab804046184359d8a929cb333d75f490323b9e1327887a172c64eafa94`, which four
public endpoints and the release wasm confirm; testnet runs the same code and is
recorded. The core inputs moved (post-quantum keys), so the core stays at v478
with its patch and `[parity] core_fingerprint` records the bump as due (D-127).

The metadata drift is breaking only through appended enum variants (`ProxyType`
`Lock`/`GammaSpend`, `VersionedOrder::Authorized`); extrinsic versions, signed
extensions and the transaction version are unchanged. Import 474 artifacts,
regenerate 98 intents and 111 reads (12 and 6 new, pending), merge stage-487
(D-125), re-derive 31 sources and list 111 changed hand ports as due, with
pending rows for 84 new files, 17 exports and 59 e2e keys (D-128). See the
[upgrade record](../../docs/compat/v488-upgrade.md). Adopted by hand with the
runtime-adopt stage commands after fixing the workflow (D-126 to D-128); no
hosted CI, oracle comparison, localnet e2e or image execution.

## 2026-11-08: core bumped from v478 to v488

A dispatched runtime-adopt run moved the held core from v478 to v488, the core
of the parity pin `v488` (D-127, D-136), carrying the reviewed core patch to
fork revision `cd1a2e6ae41bf558eef8e21d00348c5a65e77d33`. The parity pin and the runtime are unchanged.
Workflow run: <https://github.com/sam0x17/rtao/actions/runs/42502998044>.

## 2026-11-10: Finney runtime 490 adopted automatically

The hosted runtime-adopt workflow observed Finney finalize spec 490 at block
9478866 (`0xcade6ddc1b679a80a3721fd94cb9b7659b3b2892ff46f227a446d3550a5ccb60`), `:code` `0x32a16fe6163e49ae26ade2413e80b14d641c56ab4d3246d4d39013b688369d54`, confirmed it from 4 public
endpoints (release wasm: matches), and advanced parity from spec 488 to
`v490` (`d967d13588834f4f5aaa8ef4c8fc1a865d581462`, pin source `v490`). Metadata drift is `additive`. The
porting report lists 41 changed watched sources: 0 auto-blessed,
13 re-derived and checked. 20 hand port(s) remain due and are listed in `parity/port_due.toml` (`eco-tests/src/mock.rs`, `pallets/admin-utils/src/lib.rs`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/bittensor-core-py/src/keys.rs`, `sdk/bittensor-core/Cargo.toml`, `sdk/bittensor-core/src/keyfiles/mod.rs`, `sdk/bittensor-core/src/keys/mod.rs`, `sdk/bittensor-core/src/lib.rs`, `sdk/python/bittensor/_substrate.py`, `sdk/python/bittensor/_transport/extrinsics.py`, `sdk/python/bittensor/_transport/interface.py`, `sdk/python/bittensor/cli/commands/subnet_emission.py`, `sdk/python/bittensor/emission_weights.py`, `sdk/python/bittensor/intents/emission_weights.py`, `sdk/python/bittensor/intents/gamma.py`, `sdk/python/bittensor/reads/subnets.py`, `sdk/python/bittensor/sp_core.py`, `sdk/python/tests/unit/test_emission_weights.py`, `sdk/python/tests/unit/test_sp_core_keypair.py`, `sdk/python/tests/unit/test_sp_core_parity.py`); strict parity names them until they are ported and blessed. The core's inputs differ at v490; the core stays at v488 and its bump is due (`[parity] core_fingerprint`, D-127). The validated range
is unchanged. Workflow run: <https://github.com/sam0x17/rtao/actions/runs/42916062960>.

## 2026-11-11: core bumped from v488 to v490

A dispatched runtime-adopt run moved the held core from v488 to v490, the core
of the parity pin `v490` (D-127, D-136), carrying the reviewed core patch to
fork revision `d7fd8762625a93b9837cde28d496b0819a976f0e`. The parity pin and the runtime are unchanged.
Workflow run: <https://github.com/sam0x17/rtao/actions/runs/42930134628>.

## 2026-11-17: Finney runtime 491 adopted automatically

The hosted runtime-adopt workflow observed Finney finalize spec 491 at block
9524430 (`0x52fc66595803bcdacfea615cdab26c2588b4eae531aac4d24f37a9f9788a8b04`), `:code` `0x4201278656a17aff924ca24123c8e5866d569a84a7150bb0372bc7078fc6173c`, confirmed it from 4 public
endpoints (release wasm: matches), and advanced parity from spec 490 to
`v491` (`be3a11b1a5300bb58d6fbad3c629e4a926bb2f44`, pin source `v491`). Metadata drift is `breaking`. The
porting report lists 65 changed watched sources: 0 auto-blessed,
9 re-derived and checked. 28 hand port(s) remain due and are listed in `parity/port_due.toml` (`pallets/subtensor/src/utils/misc.rs`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/subnet_emission.py`, `sdk/python/bittensor/cli/commands/subnets.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/multisig_helpers.py`, `sdk/python/bittensor/cli/output.py`, `sdk/python/bittensor/cli/root_helpers.py`, `sdk/python/bittensor/cli/stake_exit.py`, `sdk/python/bittensor/cli/stake_picker.py`, `sdk/python/bittensor/cli/tx.py`, `sdk/python/bittensor/emission_weights.py`, `sdk/python/bittensor/intents/__init__.py`, `sdk/python/bittensor/intents/batch.py`, `sdk/python/bittensor/intents/coldkey.py`, `sdk/python/bittensor/intents/emission_weights.py`, `sdk/python/bittensor/intents/proxy.py`, `sdk/python/bittensor/intents/root.py`, `sdk/python/bittensor/namespaces.pyi`, `sdk/python/bittensor/reads/accounts.py`, `sdk/python/bittensor/reads/hyperparameters.py`, `sdk/python/bittensor/reads/locks.py`, `sdk/python/bittensor/reads/subnets.py`, `sdk/python/tests/unit/test_emission_weights.py`); strict parity names them until they are ported and blessed. Core and its patch are unchanged. The validated range
is unchanged. Workflow run: <https://github.com/sam0x17/rtao/actions/runs/44031502234>.

## 2026-11-19: Finney runtime 492 adopted automatically

The hosted runtime-adopt workflow observed Finney finalize spec 492 at block
9542901 (`0x231da59adbeebfb9b08522b8f8656fe054614479ebd0ef9b08750e4bad5fc7a0`), `:code` `0x22786f72f280dc968f38a10627c085eaf3ea530dd3a1621a4776882851ac3d8e`, confirmed it from 4 public
endpoints (release wasm: matches), and advanced parity from spec 491 to
`v492` (`541a50d38764acdce23578bd8ba54f80156ffb2a`, pin source `v492`). Metadata drift is `surface-unchanged`. The
porting report lists 2 changed watched sources: 0 auto-blessed,
2 re-derived and checked. 11 hand port(s) remain due and are listed in `parity/port_due.toml` (`sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/subnets.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/multisig_helpers.py`, `sdk/python/bittensor/cli/root_helpers.py`, `sdk/python/bittensor/cli/stake_exit.py`, `sdk/python/bittensor/cli/stake_picker.py`, `sdk/python/bittensor/intents/proxy.py`); strict parity names them until they are ported and blessed. Core and its patch are unchanged. The validated range
is unchanged. Workflow run: <https://github.com/sam0x17/rtao/actions/runs/44604652300>.

## 2026-11-20 Finney spec 493

The SDK advances from v492 (`541a50d38764acdce23578bd8ba54f80156ffb2a`)
to v493 (`8b407e40988ea7a251abb6dbc07a9ab7d602b740`). The pinned Finney
block is 9,549,692, hash `0x43d6c2cb48b0f3887cef8cc5cc91a585c1544abfd91e8f662ab7a17f8171ca7f`.
Entrypoint, Lite and OnFinality agreed on finality, genesis, spec,
V15/V16 metadata digests and the code bytes. The release wasm had the
same BLAKE2b-256 hash, `0x51adea39b16a2b9d60b58d430246d49312f1111b74607edc1166e47a73de4591`.
The archive endpoint did not return V16 for this check.

Hosted Finney run 44794039345 passed provenance and evidence, imported
the source and stopped during regeneration at the changed Gamma deposit
layout. D-295 records the two reviewed layouts. The manual candidate
changes Gamma reads, transaction construction, service registration and
CLI aliases. The metadata comparison found 5 breaking, 10 behavioural
and 5 additive changes. Hosted testnet run 44786356910 ran the independent
subxt comparison on byte-identical old and new metadata. Its drift report
matches the local Finney report exactly. [Finney run](https://github.com/sam0x17/rtao/actions/runs/44794039345) · [Testnet run](https://github.com/sam0x17/rtao/actions/runs/44786356910)

The porting report found 38 changed watched sources, re-derived 13 and
lists 29 outstanding hand ports, including earlier work. Ordinary parity
passed. The workspace built for all targets. The candidate CLI read
the existential deposit, timestamp and subnet 1 hyperparameters from
Finney. All 619 executed runtime, read and intent checks passed, as did
the CLI command inventory, generated command tests and subnet emission
tests. The client integration and doc tests passed. Three client tests
for shielded transaction recovery failed intermittently across local
runs. All three passed together on the same binary with their original
assertions. The final client run still recorded two failures before
that focused repeat. The Python oracle comparison remains unverified.

## 2026-11-23 Finney spec 494

Finney finalized spec 494 at block 9,570,771. Four public endpoints
agreed on the finalized block, runtime code and V15/V16 metadata.
The v494 release wasm matched the on-chain code. The parity pin moves
from v493 to v494 at `a68c6e8c65411a842fbf69269dc385aa13041391`.

The V15/V16 comparison classifies `System.Version` as breaking.
The transaction version advances from 1 to 2. D-297 records the signing
regression and delegated weight checks. The rebuilt CLI read the
existential deposit, timestamp and subnet 1 hyperparameters from Finney.
The porting report re-derives 13 source entries and lists 33 hand ports
due. The SDK uses core v490 and reports an empty validation range.
Python oracle comparison remains pending.

## 2026-11-24: Finney runtime 495

Finney activated spec 495 at block 9,578,500. This moves the parity pin to
`v495` (`e536e6bf4bfa58f1ec4506dff0147e1f9b1c1900`). Four endpoints
agreed on the runtime code and both metadata versions. The v495 release
WASM matched the on-chain code hash. The core source and signing envelope
match the prior pins. Metadata changes are additive.

The Rust root-claim and Null weight preflights use the rules of the
runtime at the pinned block. The remaining hand ports are listed in
`parity/port_due.toml`.

## 2026-11-26: Finney runtime 497 adopted automatically

The hosted runtime-adopt workflow observed Finney finalize spec 497 at block
9588342 (`0x0b153482017ee2835824e4703490c8fb0f019305ab099444bd7a85b3e03b68ed`), `:code` `0x1ef826aebed0d77300b7da09d4e3b23ad507317d72c8c01d827537643dbf2c15`, confirmed it from 4 public
endpoints (release wasm: matches), and advanced parity from spec 495 to
`v497` (`24e1fc7b12ea7ce9d390925dac602ba961997824`, pin source `v497`). Metadata drift is `surface-unchanged`. The
porting report lists 11 changed watched sources: 0 auto-blessed,
1 re-derived and checked. 27 hand port(s) remain due and are listed in `parity/port_due.toml` (`eco-tests/Cargo.toml`, `pallets/admin-utils/src/lib.rs`, `pallets/subtensor/src/utils/rate_limiting.rs`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/python/bittensor/_substrate.py`, `sdk/python/bittensor/_transport/interface.py`, `sdk/python/bittensor/cli/call.py`, `sdk/python/bittensor/cli/commands/misc.py`, `sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/subnets.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/commands/weights.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/multisig_helpers.py`, `sdk/python/bittensor/cli/root_helpers.py`, `sdk/python/bittensor/cli/stake_exit.py`, `sdk/python/bittensor/cli/stake_picker.py`, `sdk/python/bittensor/intents/proxy.py`, `sdk/python/bittensor/multisig.py`, `sdk/python/bittensor/namespaces.pyi`, `sdk/python/bittensor/snapshot.py`, `sdk/python/bittensor/sync.py`, `sdk/python/tests/unit/test_cli.py`, `sdk/python/tests/unit/test_cli_commands.py`, `sdk/python/tests/unit/test_facades.py`); strict parity names them until they are ported and blessed. Core and its patch are unchanged. The validated range
is unchanged. Workflow run: <https://github.com/sam0x17/rtao/actions/runs/45750029125>.

## 2026-12-03 Finney runtime 498

Finney activated spec 498 at block 9,638,795. The parity pin moves from v497
(`24e1fc7b12ea7ce9d390925dac602ba961997824`) to v498
(`24df82f16984c684f0380344c27c3715995cb1dd`). The v498 release WASM matches the
live runtime code hash
`0x40d46b2ecf0242659b043822302ba9a9932ef7839bf65ef349706747c911121d`.
The localnet image pin uses the release commit's image digest. The SDK uses
core v490 and Finney reports transaction version 2.

The [hosted attempt](https://github.com/sam0x17/rtao/actions/runs/47030884238)
stopped at the frozen RPC model inventory. The inventory now includes
`SubnetEmissionWeightsInfoV2` alongside the original layout. The generated
catalog records the Gamma balance read and three Gamma intents as pending.
The V15/V16 diff classifies `AdminUtils.sudo_toggle_evm_precompile` as
breaking because its enum gained the `Gamma` variant. Regeneration updates
the call descriptor. The extrinsic signing envelope passed the drift check.
The porting report found 50 changed watched sources, re-derived and checked
14, and lists 43 hand ports due in `parity/port_due.toml`. Oracle output
comparison remains unverified because neither pin has committed outputs.

The live Finney drift check confirmed the indexed v498 code hash. Public
RPC metadata, runtime reads and storage proofs matched independent Finney
archive results at the activation boundary.

## 2026-12-08 Finney runtime 499

Finney activated spec 499 at block 9,679,903. The parity pin moves
from v498 (`24df82f16984c684f0380344c27c3715995cb1dd`) to v499
(`3efc1d78cd9f64f8e27a40cada82669295782f5f`). Four finalized
endpoints agreed on the runtime code and both metadata versions.
The release Wasm matched the runtime code hash
`0x394fd5613fb6a726d1c9814e71db722921d5ecffc91bc815a0e8cfbf28a5789c`.

The metadata adds the hotkey disassociation call, error, event and
storage item. Both runtimes use transaction version 2 and the same
signing envelope. The SDK builds against core v490. The porting report found
27 changed watched sources and re-derived nine. Remaining hand ports
are listed in `parity/port_due.toml`. Oracle output comparison
remains unverified.

Local runtime, reads, intents, client and signing tests passed. The
built CLI read the existential deposit, timestamp and subnet
hyperparameters on Finney. The CLI reported that the compiled
compatibility record has no validated runtime range.

## 2026-12-18: Finney runtime 508

The parity pin moves from v499 (`3efc1d78cd9f64f8e27a40cada82669295782f5f`)
to v508 (`2ef149c0960e9e5495af2833b35574cb4e69ee8a`). The release Wasm
matches Finney's finalized runtime code hash
`0xfff89d91c8b0ad16124429cdfff864269a27cf135a4b5bd572f0890cd73ae9e9`.
The V15 and V16 metadata are pinned to the authenticated runtime. Core stays
at v490.

The signing envelope uses transaction version 3 and the empty-encoded
`CheckPqBinding` extension. A read-only Finney probe verified the compiled
metadata digest. The authenticated Wasm also validated a funded classical
transfer in an isolated fixture. It returned `BadSigner` for a migrated
account using its classical key and `Call` for a transfer under the freeze
flag. All three used the runtime's transaction validation API.

The local porting report found 314 changed watched files and re-derived 29.
The 153 remaining hand ports are recorded in `parity/port_due.toml`.

## 2026-12-18: Finney runtime 509 adopted automatically

The hosted runtime-adopt workflow observed Finney finalize spec 509 at block
9750611 (`0xfa9a7b8a2d6ba3785c88d5715176e849b4fb22725bb96a0d32c9b46604550f0d`), `:code` `0x88e1ca4c20acfa9b632874d0368cc03305d3de7bae5869fd68e63938287ead98`, confirmed it from 4 public
endpoints (release wasm: matches), and advanced parity from spec 508 to
`v509` (`30a3d5cd5ab804e570d2e0c22b278cb426687f67`, pin source `v509`). Metadata drift is `behavioural`. The
porting report lists 18 changed watched sources: 0 auto-blessed,
9 re-derived and checked. 154 hand port(s) remain due and are listed in `parity/port_due.toml` (`eco-tests/Cargo.toml`, `eco-tests/src/helpers.rs`, `eco-tests/src/mock.rs`, `pallets/admin-utils/src/lib.rs`, `pallets/subtensor/src/rpc_info/mod.rs`, `pallets/subtensor/src/subnets/serving.rs`, `pallets/subtensor/src/subnets/subnet.rs`, `pallets/subtensor/src/subnets/weights.rs`, `pallets/subtensor/src/utils/rate_limiting.rs`, `sdk/bittensor-core-py/Cargo.toml`, `sdk/bittensor-core-py/README.md`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/bittensor-core-py/src/keys.rs`, `sdk/bittensor-core-py/src/lib.rs`, `sdk/bittensor-core-py/src/runtime.rs`, `sdk/bittensor-core/Cargo.toml`, `sdk/bittensor-core/src/client.rs`, `sdk/bittensor-core/src/codec/decode.rs`, `sdk/bittensor-core/src/codec/encode.rs`, `sdk/bittensor-core/src/codec/extrinsic.rs`, `sdk/bittensor-core/src/codec/mod.rs`, `sdk/bittensor-core/src/keyfiles/mod.rs`, `sdk/bittensor-core/src/keys/base58.rs`, `sdk/bittensor-core/src/keys/encrypted_json.rs`, `sdk/bittensor-core/src/keys/mod.rs`, `sdk/bittensor-core/src/lib.rs`, `sdk/bittensor-core/src/mlkem/mod.rs`, `sdk/bittensor-core/src/pow/mod.rs`, `sdk/bittensor-core/src/signers/mod.rs`, `sdk/bittensor-core/src/timelock/epoch_schedule.rs`, `sdk/bittensor-core/src/timelock/epoch_schedule_vectors.rs`, `sdk/bittensor-core/src/timelock/mod.rs`, `sdk/bittensor-core/src/transaction.rs`, `sdk/bittensor-core/tests/e2e-manifest.json`, `sdk/bittensor-core/tests/e2e.rs`, `sdk/bittensor-core/tests/e2e_support/mod.rs`, `sdk/python/bittensor/__init__.py`, `sdk/python/bittensor/_pinned.py`, `sdk/python/bittensor/_substrate.py`, `sdk/python/bittensor/_transport/codec.py`, `sdk/python/bittensor/_transport/contract.py`, `sdk/python/bittensor/_transport/errors.py`, `sdk/python/bittensor/_transport/extrinsics.py`, `sdk/python/bittensor/_transport/interface.py`, `sdk/python/bittensor/_transport/rpc.py`, `sdk/python/bittensor/_transport/runtime_api.py`, `sdk/python/bittensor/_transport/utils/receipt.py`, `sdk/python/bittensor/balance.py`, `sdk/python/bittensor/basket_index.py`, `sdk/python/bittensor/cli/call.py`, `sdk/python/bittensor/cli/commands/collateral.py`, `sdk/python/bittensor/cli/commands/evm/__init__.py`, `sdk/python/bittensor/cli/commands/evm/precompiles_cmd.py`, `sdk/python/bittensor/cli/commands/evm/stake.py`, `sdk/python/bittensor/cli/commands/gamma.py`, `sdk/python/bittensor/cli/commands/misc.py`, `sdk/python/bittensor/cli/commands/multisig.py`, `sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/root.py`, `sdk/python/bittensor/cli/commands/root_swap.py`, `sdk/python/bittensor/cli/commands/stake.py`, `sdk/python/bittensor/cli/commands/subnet_emission.py`, `sdk/python/bittensor/cli/commands/subnets.py`, `sdk/python/bittensor/cli/commands/upgrade.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/commands/weights.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/helpers.py`, `sdk/python/bittensor/cli/intent_prompts.py`, `sdk/python/bittensor/cli/logs.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/multisig_helpers.py`, `sdk/python/bittensor/cli/null_pruning.py`, `sdk/python/bittensor/cli/output.py`, `sdk/python/bittensor/cli/prompt.py`, `sdk/python/bittensor/cli/root_helpers.py`, `sdk/python/bittensor/cli/stake_exit.py`, `sdk/python/bittensor/cli/stake_picker.py`, `sdk/python/bittensor/cli/tx.py`, `sdk/python/bittensor/cli/upgrade_helpers.py`, `sdk/python/bittensor/client.py`, `sdk/python/bittensor/emission_weights.py`, `sdk/python/bittensor/evm/addresses.py`, `sdk/python/bittensor/evm/keys.py`, `sdk/python/bittensor/evm/precompiles.py`, `sdk/python/bittensor/evm/transactions.py`, `sdk/python/bittensor/executor.py`, `sdk/python/bittensor/extension/signer.py`, `sdk/python/bittensor/http_auth.py`, `sdk/python/bittensor/intents/__init__.py`, `sdk/python/bittensor/intents/_money.py`, `sdk/python/bittensor/intents/association.py`, `sdk/python/bittensor/intents/base.py`, `sdk/python/bittensor/intents/batch.py`, `sdk/python/bittensor/intents/children.py`, `sdk/python/bittensor/intents/coldkey.py`, `sdk/python/bittensor/intents/collateral.py`, `sdk/python/bittensor/intents/crowdloan.py`, `sdk/python/bittensor/intents/emission_weights.py`, `sdk/python/bittensor/intents/evm.py`, `sdk/python/bittensor/intents/gamma.py`, `sdk/python/bittensor/intents/governance.py`, `sdk/python/bittensor/intents/leasing.py`, `sdk/python/bittensor/intents/limit_orders.py`, `sdk/python/bittensor/intents/lock.py`, `sdk/python/bittensor/intents/multisig.py`, `sdk/python/bittensor/intents/plan.py`, `sdk/python/bittensor/intents/proxy.py`, `sdk/python/bittensor/intents/registration.py`, `sdk/python/bittensor/intents/root.py`, `sdk/python/bittensor/intents/serving.py`, `sdk/python/bittensor/intents/staking.py`, `sdk/python/bittensor/intents/transfer.py`, `sdk/python/bittensor/ledger.py`, `sdk/python/bittensor/limit_orders.py`, `sdk/python/bittensor/metagraph.py`, `sdk/python/bittensor/multisig.py`, `sdk/python/bittensor/namespaces.py`, `sdk/python/bittensor/namespaces.pyi`, `sdk/python/bittensor/pow_registration.py`, `sdk/python/bittensor/reads/__init__.py`, `sdk/python/bittensor/reads/accounts.py`, `sdk/python/bittensor/reads/base.py`, `sdk/python/bittensor/reads/collateral.py`, `sdk/python/bittensor/reads/epochs.py`, `sdk/python/bittensor/reads/gamma.py`, `sdk/python/bittensor/reads/identity.py`, `sdk/python/bittensor/reads/locks.py`, `sdk/python/bittensor/reads/subnets.py`, `sdk/python/bittensor/registration_sponsorship.py`, `sdk/python/bittensor/result.py`, `sdk/python/bittensor/signing.py`, `sdk/python/bittensor/snapshot.py`, `sdk/python/bittensor/sp_core.py`, `sdk/python/bittensor/sync.py`, `sdk/python/bittensor/timelock.py`, `sdk/python/bittensor/vault/server.py`, `sdk/python/bittensor/vault/signer.py`, `sdk/python/bittensor/wallet.py`, `sdk/python/bittensor/wallets.py`, `sdk/python/codegen/emit_namespaces.py`, `sdk/python/scripts/record_golden.py`, `sdk/python/tests/unit/test_cli.py`, `sdk/python/tests/unit/test_cli_commands.py`, `sdk/python/tests/unit/test_codec_properties.py`, `sdk/python/tests/unit/test_emission_weights.py`, `sdk/python/tests/unit/test_evm.py`, `sdk/python/tests/unit/test_extension_signer.py`, `sdk/python/tests/unit/test_hyperparams_units.py`, `sdk/python/tests/unit/test_intents_table.py`, `sdk/python/tests/unit/test_rpc.py`, `sdk/python/tests/unit/test_storage_exists.py`, `sdk/python/tests/unit/test_wallet_compat.py`); strict parity names them until they are ported and blessed. The core's inputs differ at v509; the core stays at v490 and its bump is due (`[parity] core_fingerprint`, D-127). The validated range
is unchanged. Workflow run: <https://github.com/sam0x17/rtao/actions/runs/50339915379>.

## 2026-12-22: Finney runtime 601 adopted automatically

The hosted runtime-adopt workflow observed Finney finalize spec 601 at block
9774745 (`0xb620d1168ef94be15d4f205682cf4add54ecb9fb08342c374e1a8f3fe9ce79fa`), `:code` `0xa98bc8fce22ffcf5217bc9dffb6a459369be1e0fc29be14467c75121b2c2bf7c`, confirmed it from 4 public
endpoints (release wasm: matches), and advanced parity from spec 600 to
`v601` (`26b0fa5537fa93668b3292f3f00563fcc9e291f3`, pin source `v601`). Metadata drift is `behavioural`. The
porting report lists 29 changed watched sources: 0 auto-blessed,
13 re-derived and checked. 61 hand port(s) remain due and are listed in `parity/port_due.toml` (`pallets/admin-utils/src/lib.rs`, `pallets/subtensor/src/subnets/subnet.rs`, `pallets/subtensor/src/utils/misc.rs`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/bittensor-core/Cargo.toml`, `sdk/bittensor-core/src/client.rs`, `sdk/bittensor-core/src/codec/decode.rs`, `sdk/bittensor-core/src/codec/encode.rs`, `sdk/bittensor-core/src/codec/extrinsic.rs`, `sdk/bittensor-core/src/codec/mod.rs`, `sdk/bittensor-core/src/keyfiles/mod.rs`, `sdk/bittensor-core/src/keys/encrypted_json.rs`, `sdk/bittensor-core/src/keys/mod.rs`, `sdk/bittensor-core/src/lib.rs`, `sdk/bittensor-core/src/mlkem/mod.rs`, `sdk/bittensor-core/src/pow/mod.rs`, `sdk/bittensor-core/src/signers/mod.rs`, `sdk/bittensor-core/src/timelock/mod.rs`, `sdk/bittensor-core/src/transaction.rs`, `sdk/bittensor-core/tests/e2e-manifest.json`, `sdk/bittensor-core/tests/e2e.rs`, `sdk/python/bittensor/__init__.py`, `sdk/python/bittensor/_substrate.py`, `sdk/python/bittensor/_transport/codec.py`, `sdk/python/bittensor/_transport/contract.py`, `sdk/python/bittensor/_transport/extrinsics.py`, `sdk/python/bittensor/_transport/interface.py`, `sdk/python/bittensor/cli/call.py`, `sdk/python/bittensor/cli/commands/evm/__init__.py`, `sdk/python/bittensor/cli/commands/evm/precompiles_cmd.py`, `sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/stake.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/multisig_helpers.py`, `sdk/python/bittensor/cli/output.py`, `sdk/python/bittensor/cli/root_helpers.py`, `sdk/python/bittensor/cli/stake_exit.py`, `sdk/python/bittensor/cli/stake_picker.py`, `sdk/python/bittensor/cli/tx.py`, `sdk/python/bittensor/client.py`, `sdk/python/bittensor/executor.py`, `sdk/python/bittensor/intents/_root_claim_fee.py`, `sdk/python/bittensor/intents/base.py`, `sdk/python/bittensor/intents/batch.py`, `sdk/python/bittensor/intents/coldkey.py`, `sdk/python/bittensor/intents/multisig.py`, `sdk/python/bittensor/intents/proxy.py`, `sdk/python/bittensor/intents/staking.py`, `sdk/python/bittensor/pow_registration.py`, `sdk/python/bittensor/reads/locks.py`, `sdk/python/bittensor/signing.py`, `sdk/python/bittensor/sp_core.py`, `sdk/python/bittensor/sync.py`, `sdk/python/bittensor/vault/signer.py`, `sdk/python/bittensor/wallets.py`, `sdk/python/tests/unit/test_cli.py`, `sdk/python/tests/unit/test_intents_table.py`, `sdk/python/tests/unit/test_root_claim_fee.py`); strict parity names them until they are ported and blessed. The core's inputs differ at v601; the core stays at v490 and its bump is due (`[parity] core_fingerprint`, D-127). Compatibility validation for
the new inputs comes from the separate attested runs. Workflow run: <https://github.com/sam0x17/rtao/actions/runs/50940759278>.

## 2026-12-23: Finney runtime 602 adopted automatically

The hosted runtime-adopt workflow observed Finney finalize spec 602 at block
9781467 (`0x92423bdcd72da6b6e7e5c40bbfbe3f6de60e39669363bb47080cb814420006d1`), `:code` `0x2100c33536a3970b725ffea30b93234c13348884b5276fba01dd61fb1942ec67`, confirmed it from 4 public
endpoints (release wasm: matches), and advanced parity from spec 601 to
`v602` (`2b776f21d01eab2c6bab28d8157d764448fa9040`, pin source `v602`). Metadata drift is `behavioural`. The
porting report lists 45 changed watched sources: 0 auto-blessed,
12 re-derived and checked. 67 hand port(s) remain due and are listed in `parity/port_due.toml` (`pallets/admin-utils/src/lib.rs`, `pallets/subtensor/src/utils/misc.rs`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/bittensor-core/Cargo.toml`, `sdk/bittensor-core/src/client.rs`, `sdk/bittensor-core/src/codec/decode.rs`, `sdk/bittensor-core/src/codec/encode.rs`, `sdk/bittensor-core/src/codec/extrinsic.rs`, `sdk/bittensor-core/src/codec/mod.rs`, `sdk/bittensor-core/src/keyfiles/mod.rs`, `sdk/bittensor-core/src/keys/encrypted_json.rs`, `sdk/bittensor-core/src/keys/mod.rs`, `sdk/bittensor-core/src/lib.rs`, `sdk/bittensor-core/src/mlkem/mod.rs`, `sdk/bittensor-core/src/pow/mod.rs`, `sdk/bittensor-core/src/signers/mod.rs`, `sdk/bittensor-core/src/timelock/mod.rs`, `sdk/bittensor-core/src/transaction.rs`, `sdk/bittensor-core/tests/Dockerfile.localnet-fast`, `sdk/bittensor-core/tests/e2e-manifest.json`, `sdk/bittensor-core/tests/e2e.rs`, `sdk/bittensor-core/tests/e2e_support/mod.rs`, `sdk/python/bittensor/__init__.py`, `sdk/python/bittensor/_substrate.py`, `sdk/python/bittensor/_transport/codec.py`, `sdk/python/bittensor/_transport/contract.py`, `sdk/python/bittensor/_transport/extrinsics.py`, `sdk/python/bittensor/_transport/interface.py`, `sdk/python/bittensor/cli/call.py`, `sdk/python/bittensor/cli/commands/evm/__init__.py`, `sdk/python/bittensor/cli/commands/evm/precompiles_cmd.py`, `sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/root.py`, `sdk/python/bittensor/cli/commands/stake.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/multisig_helpers.py`, `sdk/python/bittensor/cli/output.py`, `sdk/python/bittensor/cli/query.py`, `sdk/python/bittensor/cli/root_helpers.py`, `sdk/python/bittensor/cli/stake_exit.py`, `sdk/python/bittensor/cli/stake_picker.py`, `sdk/python/bittensor/cli/tx.py`, `sdk/python/bittensor/client.py`, `sdk/python/bittensor/evm/addresses.py`, `sdk/python/bittensor/evm/precompiles.py`, `sdk/python/bittensor/executor.py`, `sdk/python/bittensor/intents/__init__.py`, `sdk/python/bittensor/intents/_money.py`, `sdk/python/bittensor/intents/base.py`, `sdk/python/bittensor/intents/batch.py`, `sdk/python/bittensor/intents/multisig.py`, `sdk/python/bittensor/intents/proxy.py`, `sdk/python/bittensor/intents/staking.py`, `sdk/python/bittensor/namespaces.pyi`, `sdk/python/bittensor/pow_registration.py`, `sdk/python/bittensor/reads/base.py`, `sdk/python/bittensor/reads/root.py`, `sdk/python/bittensor/signing.py`, `sdk/python/bittensor/sp_core.py`, `sdk/python/bittensor/sync.py`, `sdk/python/bittensor/wallets.py`, `sdk/python/tests/unit/test_cli.py`, `sdk/python/tests/unit/test_evm.py`, `sdk/python/tests/unit/test_intents_table.py`); strict parity names them until they are ported and blessed. The core's inputs differ at v602; the core stays at v490 and its bump is due (`[parity] core_fingerprint`, D-127). Compatibility validation for
the new inputs comes from the separate attested runs. Workflow run: <https://github.com/sam0x17/rtao/actions/runs/51197427989>.

## 2026-12-27: Finney runtime 603 adopted automatically

The hosted runtime-adopt workflow observed Finney finalize spec 603 at block
9816801 (`0x12fd7a923a8e95621e08477da7e08b9f47f9c260ef4a2c9eb6d83091eb3f03b6`), `:code` `0x7cedc4921cd7e2e6c88de0fb8a9d0ea43236f0a6b6cb8d5969c8724e273d698d`, confirmed it from 4 public
endpoints (release wasm: matches), and advanced parity from spec 602 to
`v603` (`8f13c4442fd62a29c7f850e1244cc9053104ebb1`, pin source `v603`). Metadata drift is `additive`. The
porting report lists 13 changed watched sources: 0 auto-blessed,
7 re-derived and checked. 37 hand port(s) remain due and are listed in `parity/port_due.toml` (`pallets/admin-utils/src/lib.rs`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/bittensor-core/Cargo.toml`, `sdk/bittensor-core/src/client.rs`, `sdk/bittensor-core/src/codec/extrinsic.rs`, `sdk/bittensor-core/src/codec/mod.rs`, `sdk/bittensor-core/src/keyfiles/mod.rs`, `sdk/bittensor-core/src/keys/encrypted_json.rs`, `sdk/bittensor-core/src/keys/mod.rs`, `sdk/bittensor-core/src/lib.rs`, `sdk/bittensor-core/src/mlkem/mod.rs`, `sdk/bittensor-core/src/signers/mod.rs`, `sdk/bittensor-core/src/transaction.rs`, `sdk/bittensor-core/tests/Dockerfile.localnet-fast`, `sdk/bittensor-core/tests/e2e-manifest.json`, `sdk/bittensor-core/tests/e2e.rs`, `sdk/bittensor-core/tests/e2e_support/mod.rs`, `sdk/python/bittensor/__init__.py`, `sdk/python/bittensor/_substrate.py`, `sdk/python/bittensor/_transport/codec.py`, `sdk/python/bittensor/_transport/contract.py`, `sdk/python/bittensor/_transport/extrinsics.py`, `sdk/python/bittensor/_transport/interface.py`, `sdk/python/bittensor/cli/call.py`, `sdk/python/bittensor/cli/commands/evm/__init__.py`, `sdk/python/bittensor/cli/commands/evm/precompiles_cmd.py`, `sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/output.py`, `sdk/python/bittensor/executor.py`, `sdk/python/bittensor/intents/proxy.py`, `sdk/python/bittensor/intents/staking.py`, `sdk/python/bittensor/signing.py`, `sdk/python/bittensor/sp_core.py`); strict parity names them until they are ported and blessed. The core's inputs differ at v603; the core stays at v490 and its bump is due (`[parity] core_fingerprint`, D-127). Compatibility validation for
the new inputs comes from the separate attested runs. Workflow run: <https://github.com/sam0x17/rtao/actions/runs/52172396695>.

## 2026-12-30: Finney runtime 604 adopted automatically

The hosted runtime-adopt workflow observed Finney finalize spec 604 at block
9832286 (`0x31683dc8ffc1d3f53e069bf65c6ee996a95c5c23f4e2e472b738af57867fcaeb`), `:code` `0xd64f4d424435dc3fe6938f9ffaea60394fc3f2aff4640241715c7f7e143dbcaf`, confirmed it from 4 public
endpoints (release wasm: matches), and advanced parity from spec 603 to
`v604` (`c8bd005c7df37d4144a8d11881c51f6cfd2392d1`, pin source `v604`). Metadata drift is `additive`. The
porting report lists 36 changed watched sources: 0 auto-blessed,
16 re-derived and checked. 39 hand port(s) remain due and are listed in `parity/port_due.toml` (`pallets/subtensor/src/subnets/subnet.rs`, `pallets/subtensor/src/subnets/weights.rs`, `pallets/subtensor/src/utils/misc.rs`, `pallets/subtensor/src/utils/rate_limiting.rs`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/bittensor-core/Cargo.toml`, `sdk/bittensor-core/src/client.rs`, `sdk/bittensor-core/src/codec/extrinsic.rs`, `sdk/bittensor-core/src/codec/mod.rs`, `sdk/bittensor-core/src/keyfiles/mod.rs`, `sdk/bittensor-core/src/keys/encrypted_json.rs`, `sdk/bittensor-core/src/keys/mod.rs`, `sdk/bittensor-core/src/lib.rs`, `sdk/bittensor-core/src/mlkem/mod.rs`, `sdk/bittensor-core/src/signers/mod.rs`, `sdk/bittensor-core/src/transaction.rs`, `sdk/bittensor-core/tests/e2e.rs`, `sdk/python/bittensor/__init__.py`, `sdk/python/bittensor/_substrate.py`, `sdk/python/bittensor/_transport/codec.py`, `sdk/python/bittensor/_transport/contract.py`, `sdk/python/bittensor/_transport/extrinsics.py`, `sdk/python/bittensor/_transport/interface.py`, `sdk/python/bittensor/cli/call.py`, `sdk/python/bittensor/cli/commands/evm/__init__.py`, `sdk/python/bittensor/cli/commands/evm/precompiles_cmd.py`, `sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/output.py`, `sdk/python/bittensor/executor.py`, `sdk/python/bittensor/intents/__init__.py`, `sdk/python/bittensor/intents/coldkey.py`, `sdk/python/bittensor/intents/proxy.py`, `sdk/python/bittensor/result.py`, `sdk/python/bittensor/signing.py`, `sdk/python/bittensor/sp_core.py`); strict parity names them until they are ported and blessed. The core's inputs differ at v604; the core stays at v490 and its bump is due (`[parity] core_fingerprint`, D-127). Compatibility validation for
the new inputs comes from the separate attested runs. Workflow run: <https://github.com/sam0x17/rtao/actions/runs/52649494244>.

## 2026-12-30: Finney runtime 607 adopted automatically

The hosted runtime-adopt workflow observed Finney finalize spec 607 at block
9836821 (`0x6d4096f1e6fd5045954be80d1e60d121bb7e958ae5efb6e4dcd8a430f0fddc32`), `:code` `0xb6434495131bfea122ee0ce11023128fddeda0a35a18b4a143563376e0fdfbce`, confirmed it from 4 public
endpoints (release wasm: matches), and advanced parity from spec 604 to
`v607` (`f28fe2cc5b6354987f56e90626a4657fb78a03fa`, pin source `v607`). Metadata drift is `surface-unchanged`. The
porting report lists 3 changed watched sources: 0 auto-blessed,
0 re-derived and checked. 41 hand port(s) remain due and are listed in `parity/port_due.toml` (`pallets/subtensor/src/subnets/subnet.rs`, `pallets/subtensor/src/subnets/weights.rs`, `pallets/subtensor/src/utils/misc.rs`, `pallets/subtensor/src/utils/rate_limiting.rs`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/bittensor-core/Cargo.toml`, `sdk/bittensor-core/src/client.rs`, `sdk/bittensor-core/src/codec/extrinsic.rs`, `sdk/bittensor-core/src/codec/mod.rs`, `sdk/bittensor-core/src/keyfiles/mod.rs`, `sdk/bittensor-core/src/keys/encrypted_json.rs`, `sdk/bittensor-core/src/keys/mod.rs`, `sdk/bittensor-core/src/lib.rs`, `sdk/bittensor-core/src/mlkem/mod.rs`, `sdk/bittensor-core/src/signers/mod.rs`, `sdk/bittensor-core/src/transaction.rs`, `sdk/bittensor-core/tests/Dockerfile.localnet-fast`, `sdk/bittensor-core/tests/e2e.rs`, `sdk/python/bittensor/__init__.py`, `sdk/python/bittensor/_substrate.py`, `sdk/python/bittensor/_transport/codec.py`, `sdk/python/bittensor/_transport/contract.py`, `sdk/python/bittensor/_transport/extrinsics.py`, `sdk/python/bittensor/_transport/interface.py`, `sdk/python/bittensor/_transport/rpc.py`, `sdk/python/bittensor/cli/call.py`, `sdk/python/bittensor/cli/commands/evm/__init__.py`, `sdk/python/bittensor/cli/commands/evm/precompiles_cmd.py`, `sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/output.py`, `sdk/python/bittensor/executor.py`, `sdk/python/bittensor/intents/__init__.py`, `sdk/python/bittensor/intents/coldkey.py`, `sdk/python/bittensor/intents/proxy.py`, `sdk/python/bittensor/result.py`, `sdk/python/bittensor/signing.py`, `sdk/python/bittensor/sp_core.py`); strict parity names them until they are ported and blessed. The core's inputs differ at v607; the core stays at v490 and its bump is due (`[parity] core_fingerprint`, D-127). Compatibility validation for
the new inputs comes from the separate attested runs. Workflow run: <https://github.com/sam0x17/rtao/actions/runs/52826445267>.

## 2027-01-01: Finney runtime 608 adopted automatically

The hosted runtime-adopt workflow observed Finney finalize spec 608 at block
9845570 (`0x4789fb51d01c061e043939a8e5bab661967c5c8479990e43f03bd41618637fac`), `:code` `0x7e4ef57ed4b256a5af6f2552eb9099f61a39e279bae412e00a91b04c59128f3f`, confirmed it from 4 public
endpoints (release wasm: matches), and advanced parity from spec 607 to
`v608` (`f07227d6c0b25bfe630a269b71b74defd87be922`, pin source `v608`). Metadata drift is `surface-unchanged`. The
porting report lists 0 changed watched sources: 0 auto-blessed,
0 re-derived and checked. 41 hand port(s) remain due and are listed in `parity/port_due.toml` (`pallets/subtensor/src/subnets/subnet.rs`, `pallets/subtensor/src/subnets/weights.rs`, `pallets/subtensor/src/utils/misc.rs`, `pallets/subtensor/src/utils/rate_limiting.rs`, `sdk/bittensor-core-py/pyproject.toml`, `sdk/bittensor-core/Cargo.toml`, `sdk/bittensor-core/src/client.rs`, `sdk/bittensor-core/src/codec/extrinsic.rs`, `sdk/bittensor-core/src/codec/mod.rs`, `sdk/bittensor-core/src/keyfiles/mod.rs`, `sdk/bittensor-core/src/keys/encrypted_json.rs`, `sdk/bittensor-core/src/keys/mod.rs`, `sdk/bittensor-core/src/lib.rs`, `sdk/bittensor-core/src/mlkem/mod.rs`, `sdk/bittensor-core/src/signers/mod.rs`, `sdk/bittensor-core/src/transaction.rs`, `sdk/bittensor-core/tests/Dockerfile.localnet-fast`, `sdk/bittensor-core/tests/e2e.rs`, `sdk/python/bittensor/__init__.py`, `sdk/python/bittensor/_substrate.py`, `sdk/python/bittensor/_transport/codec.py`, `sdk/python/bittensor/_transport/contract.py`, `sdk/python/bittensor/_transport/extrinsics.py`, `sdk/python/bittensor/_transport/interface.py`, `sdk/python/bittensor/_transport/rpc.py`, `sdk/python/bittensor/cli/call.py`, `sdk/python/bittensor/cli/commands/evm/__init__.py`, `sdk/python/bittensor/cli/commands/evm/precompiles_cmd.py`, `sdk/python/bittensor/cli/commands/proxy.py`, `sdk/python/bittensor/cli/commands/wallet.py`, `sdk/python/bittensor/cli/context.py`, `sdk/python/bittensor/cli/globals.py`, `sdk/python/bittensor/cli/main.py`, `sdk/python/bittensor/cli/output.py`, `sdk/python/bittensor/executor.py`, `sdk/python/bittensor/intents/__init__.py`, `sdk/python/bittensor/intents/coldkey.py`, `sdk/python/bittensor/intents/proxy.py`, `sdk/python/bittensor/result.py`, `sdk/python/bittensor/signing.py`, `sdk/python/bittensor/sp_core.py`); strict parity names them until they are ported and blessed. The core's inputs differ at v608; the core stays at v490 and its bump is due (`[parity] core_fingerprint`, D-127). Compatibility validation for
the new inputs comes from the separate attested runs. Workflow run: <https://github.com/sam0x17/rtao/actions/runs/53065416781>.

## Recording the next change

The `runtime-adopt` workflow appends an entry itself when it adopts a Finney
runtime automatically: the observed block and `:code`, the live evidence, the
old and new parity pin, the drift class, the porting report's counts, any hand
ports left due in `parity/port_due.toml` and the workflow run. A maintainer
who finishes a red adoption by hand writes the entry as below.

Append an entry when a pin changes. Include the old and new tag/commit, affected
contracts and native consumers, the porting-report findings, intentional
differences and the exact hosted validation results. Keep an input change
separate from later adoption or execution results.

Include the oracle output comparison when authenticated outputs exist for both
states. If either side is absent, stale or unexecuted, record that limitation
and leave the comparison unverified. An unchanged pin or absent output does
not establish an empty behavioral diff. The [upgrade guide](upgrades.md)
describes how callers handle runtime compatibility between pin refreshes.
