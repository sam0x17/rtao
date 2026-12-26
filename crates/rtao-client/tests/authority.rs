// Derived from RaoFoundation/subtensor sdk/python/bittensor/mldsa_signing.py @ b6a81d144078eac18bd25c3af7cb31579bb670f3 (Apache-2.0); modified by rtao.
//! Hashed and post-quantum signing from chain-read authority (D-147).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use rtao_client::{
    BlockRef, Client, ClientConfig, ClientError, Inclusion, Mortality, Network, NoncePolicy,
    Period, SubmitFailure, SubmitOptions,
};
use rtao_core::keys::{CRYPTO_HASHED, CRYPTO_HASHED_ED25519, CRYPTO_MLDSA65_FIXED, Keypair};
use rtao_primitives::{AuthorityType, MLDSA_PROOF_LENGTH, receiving::descriptor_value};
use rtao_signer::{
    AuthoritySigner, AuthorizationProof, AuthorizationRequest, BoxFuture, KeypairAuthoritySigner,
};
use rtao_testkit::{FakeChain, FakeState, SubmitScript};
use serde_json::json;
use subxt_rpcs::RpcClient;

fn config() -> ClientConfig {
    let mut cfg = ClientConfig::new(Network::resolve_with("local", |_| None).unwrap()).unwrap();
    cfg.track_heads = false;
    cfg.runtime_cache_dir = None;
    cfg.config_store = None;
    cfg
}

fn signer(crypto: u8) -> KeypairAuthoritySigner {
    KeypairAuthoritySigner::new(Keypair::from_seed(&[7; 32], crypto).unwrap()).unwrap()
}

/// Enabled hashed accounts, the signer registered at `generation` and its
/// confirmed nonce `nonce` (also the pool's next index).
fn state(signer: &dyn AuthoritySigner, generation: u64, nonce: u64) -> FakeState {
    let mut state = FakeState::default();
    let account = signer.account();
    state
        .seed_python("AdminUtils", "HashedAccountsEnabled", &[], json!(true))
        .unwrap();
    state
        .seed_python(
            "System",
            "Account",
            &[json!(account)],
            json!({"nonce": nonce}),
        )
        .unwrap();
    state.set_nonce(account.to_string(), nonce);
    if !signer.authority_type().is_stateless() {
        let storage = signer.authority_type().records_storage();
        let commitment = signer.commitment(generation).unwrap();
        state
            .seed_python(
                "HashedAccounts",
                storage,
                &[json!(account)],
                json!({
                    "descriptor": descriptor_value(signer.descriptor()).unwrap(),
                    "generation": generation,
                    "commitment": format!("0x{}", hex::encode(commitment)),
                }),
            )
            .unwrap();
    }
    state
}

async fn connect(state: FakeState) -> (Client, FakeChain) {
    let fake = FakeChain::from_state(state);
    let client = Client::from_rpc(RpcClient::new(fake.clone()), config())
        .await
        .unwrap();
    (client, fake)
}

async fn remark(client: &Client) -> rtao_runtime::CallBytes {
    rtao_runtime::calls::system::remark(vec![1, 2, 3])
        .compose(&client.refresh_runtime().await.unwrap())
        .unwrap()
}

fn refusal(error: ClientError) -> String {
    match error {
        ClientError::SigningDisabled { reason } => reason,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[tokio::test]
async fn rotating_accounts_sign_at_the_chain_generation_and_submit() {
    for crypto in [CRYPTO_HASHED, CRYPTO_HASHED_ED25519] {
        let signer = signer(crypto);
        let (client, fake) = connect(state(&signer, 3, 5)).await;
        let snapshot = client
            .hashed_snapshot(&signer, BlockRef::Best)
            .await
            .unwrap();
        assert_eq!((snapshot.generation, snapshot.nonce), (3, 5));
        assert_eq!(snapshot.commitment, signer.commitment(3).unwrap());
        let signed = client
            .sign_authorized(
                remark(&client).await,
                &signer,
                &SubmitOptions::default(),
                &snapshot,
                0,
            )
            .await
            .unwrap();
        assert_eq!(signed.nonce, 5);
        // The core decodes the extrinsic with its rotating signer address.
        let runtime = client.refresh_runtime().await.unwrap();
        let decoded = runtime
            .core()
            .decode_extrinsic(&signed.bytes, true)
            .unwrap();
        assert!(format!("{decoded:?}").contains("System"));
        // A Shield inner proof is the next generation at the next nonce.
        let inner = client
            .sign_authorized(
                remark(&client).await,
                &signer,
                &SubmitOptions::default(),
                &snapshot,
                1,
            )
            .await
            .unwrap();
        assert_eq!(inner.nonce, 6);
        assert!(
            client
                .sign_authorized(
                    remark(&client).await,
                    &signer,
                    &SubmitOptions::default(),
                    &snapshot,
                    2,
                )
                .await
                .is_err()
        );
        fake.mutate_state(|state| {
            state.queue_submit(SubmitScript::InBlockThenFinalized { events: json!([]) })
        });
        let report = client
            .submit_authorized(remark(&client).await, &signer, &SubmitOptions::default())
            .await
            .unwrap();
        assert_eq!(report.inclusion, Inclusion::Finalized);
    }
}

#[tokio::test]
async fn rotating_accounts_refuse_unverifiable_or_pending_authority() {
    let signer = signer(CRYPTO_HASHED);
    // Disabled on chain.
    let mut disabled = state(&signer, 0, 0);
    disabled
        .seed_python("AdminUtils", "HashedAccountsEnabled", &[], json!(false))
        .unwrap();
    let (client, _) = connect(disabled).await;
    let error = client
        .hashed_snapshot(&signer, BlockRef::Finalized)
        .await
        .unwrap_err();
    assert_eq!(
        refusal(error),
        "hashed accounts are not enabled on this chain"
    );
    // Not registered.
    let other =
        KeypairAuthoritySigner::new(Keypair::from_seed(&[8; 32], CRYPTO_HASHED).unwrap()).unwrap();
    let (client, fake) = connect(state(&signer, 0, 0)).await;
    let error = client
        .hashed_snapshot(&other, BlockRef::Finalized)
        .await
        .unwrap_err();
    assert!(refusal(error).starts_with("hashed account is not registered"));
    // The chain's commitment is not this key's at the recorded generation.
    let account = signer.account();
    fake.mutate_state(|state| {
        state
            .seed_python(
                "HashedAccounts",
                "Accounts",
                &[json!(account)],
                json!({
                    "descriptor": descriptor_value(signer.descriptor()).unwrap(),
                    "generation": 2,
                    "commitment": format!("0x{}", hex::encode(signer.commitment(1).unwrap())),
                }),
            )
            .unwrap()
    });
    let snapshot = client
        .hashed_snapshot(&signer, BlockRef::Finalized)
        .await
        .unwrap();
    let error = client
        .sign_authorized(
            remark(&client).await,
            &signer,
            &SubmitOptions::default(),
            &snapshot,
            0,
        )
        .await
        .unwrap_err();
    assert_eq!(
        refusal(error),
        "derived hashed signing key does not match the current on-chain commitment"
    );
    // A pending transaction (pool ahead of the confirmed nonce) and an
    // explicit nonce other than the confirmed one are refused before sending.
    let (client, fake) = connect(state(&signer, 0, 4)).await;
    fake.mutate_state(|state| state.set_nonce(account.to_string(), 5));
    let error = client
        .submit_authorized(remark(&client).await, &signer, &SubmitOptions::default())
        .await
        .unwrap_err();
    let SubmitFailure::Client(error) = error else {
        panic!("expected a client refusal");
    };
    assert!(refusal(error).starts_with("hashed account has a pending transaction"));
    fake.mutate_state(|state| state.set_nonce(account.to_string(), 4));
    let opts = SubmitOptions {
        nonce: NoncePolicy::Explicit(9),
        ..SubmitOptions::default()
    };
    let error = client
        .submit_authorized(remark(&client).await, &signer, &opts)
        .await
        .unwrap_err();
    let SubmitFailure::Client(error) = error else {
        panic!("expected a client refusal");
    };
    assert!(refusal(error).starts_with("hashed accounts must use the current on-chain nonce"));
    assert!(
        !fake
            .requests()
            .iter()
            .any(|request| request.method.starts_with("author_submit"))
    );
    // A snapshot of another account is refused.
    let error = client
        .sign_authorized(
            remark(&client).await,
            &other,
            &SubmitOptions::default(),
            &client
                .hashed_snapshot(&signer, BlockRef::Best)
                .await
                .unwrap(),
            0,
        )
        .await
        .unwrap_err();
    assert_eq!(
        refusal(error),
        "hashed signing snapshot does not match the pinned account authority"
    );
}

#[tokio::test]
async fn standard_post_quantum_accounts_need_no_registration_and_pipeline() {
    let signer = signer(CRYPTO_MLDSA65_FIXED);
    assert_eq!(signer.authority_type(), AuthorityType::MlDsa65Fixed);
    let (client, fake) = connect(state(&signer, 0, 2)).await;
    let snapshot = client.prepare_hashed_snapshot(&signer).await.unwrap();
    assert_eq!((snapshot.generation, snapshot.nonce), (0, 2));
    assert_eq!(snapshot.commitment, signer.descriptor()[2..]);
    let signed = client
        .sign_authorized(
            remark(&client).await,
            &signer,
            &SubmitOptions::default(),
            &snapshot,
            0,
        )
        .await
        .unwrap();
    assert!(signed.bytes.len() > MLDSA_PROOF_LENGTH);
    for _ in 0..2 {
        fake.mutate_state(|state| {
            state.queue_submit(SubmitScript::InBlockThenFinalized { events: json!([]) })
        });
    }
    client
        .submit_authorized(remark(&client).await, &signer, &SubmitOptions::default())
        .await
        .unwrap();
    // The lease advanced locally: the next transaction takes the next nonce.
    assert_eq!(
        client.nonces().cached(&signer.account().to_string()).await,
        Some(2)
    );
}

/// Signs a generation other than the requested one: its proof is well formed
/// but must not verify against the chain-read authority.
struct WrongGeneration(KeypairAuthoritySigner);

impl AuthoritySigner for WrongGeneration {
    fn account(&self) -> rtao_primitives::AccountId {
        self.0.account()
    }
    fn authority_type(&self) -> AuthorityType {
        self.0.authority_type()
    }
    fn descriptor(&self) -> &[u8] {
        self.0.descriptor()
    }
    fn commitment(&self, generation: u64) -> Result<Vec<u8>, rtao_signer::SignerError> {
        self.0.commitment(generation)
    }
    fn sign_authorization<'a>(
        &'a self,
        request: &'a AuthorizationRequest<'a>,
    ) -> BoxFuture<'a, Result<AuthorizationProof, rtao_signer::SignerError>> {
        Box::pin(async move {
            let shifted = AuthorizationRequest {
                generation: request.generation + 1,
                ..*request
            };
            self.0.sign_authorization(&shifted).await
        })
    }
}

#[tokio::test]
async fn proofs_that_do_not_verify_against_chain_authority_are_never_sent() {
    let signer = WrongGeneration(signer(CRYPTO_HASHED));
    let (client, fake) = connect(state(&signer, 1, 0)).await;
    let error = client
        .submit_authorized(remark(&client).await, &signer, &SubmitOptions::default())
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains(
            "authorization proof does not verify against the account's on-chain authority"
        ),
        "{error}"
    );
    assert!(
        !fake
            .requests()
            .iter()
            .any(|request| request.method.starts_with("author_submit"))
    );
}

#[test]
fn keypair_authority_signers_refuse_classical_keys() {
    let classical = Keypair::from_seed(&[7; 32], rtao_core::keys::CRYPTO_SR25519).unwrap();
    assert!(KeypairAuthoritySigner::new(classical).is_err());
    let signer = signer(CRYPTO_HASHED);
    assert!(
        signer
            .expect_identity(signer.account(), &[1, 1, 0])
            .is_err()
    );
    signer
        .expect_identity(signer.account(), signer.descriptor())
        .unwrap();
    assert!(!format!("{signer:?}").contains("seed"));
}

fn decoded_nonce(client_runtime: &rtao_runtime::RuntimeHandle, bytes: &[u8]) -> u128 {
    use rtao_core::value_ext::ValueExt;
    client_runtime
        .core()
        .decode_extrinsic(bytes, true)
        .unwrap()
        .field("nonce")
        .and_then(ValueExt::as_u128)
        .unwrap()
}

#[tokio::test]
async fn authority_signers_submit_through_the_ordinary_signer_path() {
    // D-149: a KeypairAuthoritySigner is a Signer whose authority() routes
    // Client::submit to the authorization path.
    for crypto in [CRYPTO_HASHED, CRYPTO_MLDSA65_FIXED] {
        let signer = signer(crypto);
        let (client, fake) = connect(state(&signer, 3, 5)).await;
        fake.mutate_state(|state| {
            state.queue_submit(SubmitScript::InBlockThenFinalized { events: json!([]) })
        });
        let as_signer: &dyn rtao_signer::Signer = &signer;
        assert!(as_signer.authority().is_some());
        let report = client
            .submit(remark(&client).await, as_signer, &SubmitOptions::default())
            .await
            .unwrap();
        assert_eq!(report.inclusion, Inclusion::Finalized);
        let submitted = fake.mutate_state(|state| state.submissions.clone());
        assert_eq!(submitted.len(), 1);
        let runtime = client.refresh_runtime().await.unwrap();
        assert_eq!(decoded_nonce(&runtime, &submitted[0]), 5);
        assert!(submitted[0].len() > signer.authority_type().proof_length());
    }
}

#[tokio::test]
async fn rotating_accounts_refuse_caller_owned_leases() {
    let signer = signer(CRYPTO_HASHED);
    let (client, _fake) = connect(state(&signer, 0, 1)).await;
    let lease = client.nonces().lease(&signer.account()).await.unwrap();
    let error = client
        .submit_leased(
            remark(&client).await,
            &signer,
            lease,
            &SubmitOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("sign at their confirmed nonce"),
        "{error}"
    );
}

#[tokio::test]
async fn shield_pairs_sign_both_proofs_from_one_snapshot() {
    for crypto in [CRYPTO_HASHED, CRYPTO_MLDSA65_FIXED] {
        let signer = signer(crypto);
        let mut state = state(&signer, 3, 5);
        state
            .seed_constant("Aura", "SlotDuration", json!(1))
            .unwrap();
        state
            .seed_typed("MevShield", "NextKey", (), vec![0u8; 1184])
            .unwrap();
        let (client, fake) = connect(state).await;
        client
            .submit_shielded(
                remark(&client).await,
                &signer,
                &rtao_client::ShieldOptions {
                    wait: rtao_client::Wait::Pool,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let submitted = fake.mutate_state(|state| state.submissions.clone());
        assert_eq!(submitted.len(), 1, "only the carrier is broadcast");
        let runtime = client.refresh_runtime().await.unwrap();
        // The carrier takes nonce n; its sealed inner, n + 1.
        assert_eq!(decoded_nonce(&runtime, &submitted[0]), 5);
        assert_eq!(
            client.nonces().cached(&signer.account().to_string()).await,
            Some(6)
        );
    }
}

#[tokio::test]
async fn fee_probes_price_the_signing_scheme_proof_length() {
    let signer = signer(CRYPTO_MLDSA65_FIXED);
    let (client, fake) = connect(state(&signer, 0, 0)).await;
    let call = remark(&client).await;
    let probe_length = |fake: &FakeChain, since: usize| {
        let requests = fake.requests();
        let request = requests[since..]
            .iter()
            .rev()
            .find(|request| {
                request.method == "state_call"
                    && request.params[0] == "TransactionPaymentApi_query_info"
            })
            .expect("fee probe")
            .clone();
        request.params[1].as_str().unwrap().len()
    };
    let start = fake.requests().len();
    client
        .estimate_weight(
            call.clone(),
            signer.account(),
            rtao_primitives::CryptoType::Sr25519,
        )
        .await
        .unwrap();
    let classical = probe_length(&fake, start);
    let start = fake.requests().len();
    let as_signer: &dyn rtao_signer::Signer = &signer;
    client
        .estimate_weight_as(
            call,
            signer.account(),
            rtao_client::ProbeSigner::of(as_signer),
        )
        .await
        .unwrap();
    let authority = probe_length(&fake, start);
    // Hex characters: the proof replaces the 64-byte signature.
    assert!(
        authority - classical >= 2 * (MLDSA_PROOF_LENGTH - 64),
        "{classical} {authority}"
    );
}

#[tokio::test]
async fn pinned_fee_probe_quotes_the_snapshot_without_using_the_pool_nonce() {
    let signer = signer(CRYPTO_HASHED);
    let (client, fake) = connect(state(&signer, 0, 64)).await;
    let snapshot = rtao_client::View::pin(&client).await.unwrap();
    let call = remark(&client).await;
    let start = fake.requests().len();
    snapshot
        .estimate_weight_as(
            call,
            signer.account(),
            rtao_client::ProbeSigner::Classical(rtao_primitives::CryptoType::Sr25519),
        )
        .await
        .unwrap();

    let requests = fake.requests();
    let requests = &requests[start..];
    let query = requests
        .iter()
        .find(|row| {
            row.method == "state_call" && row.params[0] == "TransactionPaymentApi_query_info"
        })
        .expect("snapshot fee probe");
    let hash = format!("0x{}", hex::encode(snapshot.block().hash.0));
    assert_eq!(query.params[2], hash);
    assert!(
        !requests
            .iter()
            .any(|row| row.method == "system_accountNextIndex")
    );
}

#[tokio::test]
async fn offline_post_quantum_requests_round_trip_sign_and_submit() {
    use rtao_client::{PreparedPqExtrinsic, sign_prepared_pq};
    use rtao_core::keys::CRYPTO_MLDSA65;
    for crypto in [CRYPTO_MLDSA65_FIXED, CRYPTO_MLDSA65] {
        let signer = signer(crypto);
        let (client, fake) = connect(state(&signer, 2, 6)).await;
        let prepared = client
            .prepare_pq_call(
                remark(&client).await,
                signer.descriptor(),
                &SubmitOptions::default(),
            )
            .await
            .unwrap();
        assert_eq!(prepared.authority.nonce, 6);
        assert_eq!(
            prepared.authority.generation,
            if signer.authority_type().is_stateless() {
                0
            } else {
                2
            }
        );
        // The exported request is Python's format and parses back unchanged.
        let json = prepared.to_json().unwrap();
        assert_eq!(json["format"], rtao_client::MLDSA_REQUEST_FORMAT);
        let parsed = PreparedPqExtrinsic::from_json(&json).unwrap();
        assert_eq!(parsed, prepared);
        // An inconsistent payload or field set is refused on parse.
        let mut payload = json.clone();
        payload["unsigned"]["payload"] = json!("0x00");
        assert!(PreparedPqExtrinsic::from_json(&payload).is_err());
        let mut extra = json.clone();
        extra["extra"] = json!(1);
        assert!(PreparedPqExtrinsic::from_json(&extra).is_err());
        // A changed reviewed field no longer matches the extension bytes the
        // trusted metadata rebuilds, so it is never signed.
        let runtime = client.refresh_runtime().await.unwrap();
        let mut tampered = json.clone();
        tampered["unsigned"]["tip"] = json!(1);
        let tampered = PreparedPqExtrinsic::from_json(&tampered).unwrap();
        assert!(
            sign_prepared_pq(&tampered, &signer, &runtime, prepared.genesis_hash)
                .await
                .is_err()
        );
        // Offline signing needs the trusted chain identity.
        assert!(
            sign_prepared_pq(&parsed, &signer, &runtime, rtao_primitives::H256([0; 32]))
                .await
                .is_err()
        );
        let proof = sign_prepared_pq(&parsed, &signer, &runtime, prepared.genesis_hash)
            .await
            .unwrap();
        // A proof for another payload never verifies.
        let request = AuthorizationRequest {
            payload: b"other",
            call: b"",
            generation: parsed.authority.generation,
            purpose: rtao_signer::SignPurpose::Extrinsic,
        };
        let other = signer.sign_authorization(&request).await.unwrap();
        assert!(
            client
                .submit_pq_proof(&parsed, &other.bytes, &SubmitOptions::default())
                .await
                .is_err()
        );
        fake.mutate_state(|state| {
            state.queue_submit(SubmitScript::InBlockThenFinalized { events: json!([]) })
        });
        client
            .submit_pq_proof(&parsed, &proof.bytes, &SubmitOptions::default())
            .await
            .unwrap();
        let submitted = fake.mutate_state(|state| state.submissions.clone());
        assert_eq!(submitted.len(), 1);
        assert_eq!(decoded_nonce(&runtime, &submitted[0]), 6);
    }
}

#[tokio::test]
async fn offline_requests_refuse_classical_descriptors_and_changed_authority() {
    let classical = signer(CRYPTO_HASHED);
    let (client, _fake) = connect(state(&classical, 0, 0)).await;
    assert!(
        client
            .prepare_pq_call(
                remark(&client).await,
                classical.descriptor(),
                &SubmitOptions::default()
            )
            .await
            .is_err()
    );
    let signer = signer(rtao_core::keys::CRYPTO_MLDSA65);
    let (client, fake) = connect(state(&signer, 1, 0)).await;
    let prepared = client
        .prepare_pq_call(
            remark(&client).await,
            signer.descriptor(),
            &SubmitOptions::default(),
        )
        .await
        .unwrap();
    let runtime = client.refresh_runtime().await.unwrap();
    let proof = rtao_client::sign_prepared_pq(&prepared, &signer, &runtime, prepared.genesis_hash)
        .await
        .unwrap();
    // The account rotated since preparation: the proof is not submitted.
    let account = signer.account();
    fake.mutate_state(|state| {
        state
            .seed_python(
                "HashedAccounts",
                signer.authority_type().records_storage(),
                &[json!(account)],
                json!({
                    "descriptor": descriptor_value(signer.descriptor()).unwrap(),
                    "generation": 2,
                    "commitment": format!("0x{}", hex::encode(signer.commitment(2).unwrap())),
                }),
            )
            .unwrap();
    });
    let error = client
        .submit_pq_proof(&prepared, &proof.bytes, &SubmitOptions::default())
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("changed since preparation"),
        "{error}"
    );
    assert!(fake.mutate_state(|state| state.submissions.is_empty()));
}

fn explicit_nonce(nonce: u64) -> SubmitOptions {
    SubmitOptions {
        nonce: NoncePolicy::Explicit(nonce),
        ..SubmitOptions::default()
    }
}

#[tokio::test]
async fn offline_fixed_key_uses_the_requested_nonce_without_reserving_it() {
    let signer = signer(CRYPTO_MLDSA65_FIXED);
    let (client, fake) = connect(state(&signer, 0, 6)).await;
    let account = signer.account().to_string();
    fake.mutate_state(|s| s.set_nonce(account.clone(), 8));
    let call = remark(&client).await;
    let start = fake.requests().len();
    for nonce in [6, 7, 9, u64::from(u32::MAX) - 1] {
        let request = client
            .prepare_pq_call(call.clone(), signer.descriptor(), &explicit_nonce(nonce))
            .await
            .unwrap();
        assert_eq!(request.authority.nonce, nonce);
        let parsed =
            rtao_client::PreparedPqExtrinsic::from_json(&request.to_json().unwrap()).unwrap();
        assert_eq!(parsed, request);
    }
    for nonce in [5, u64::from(u32::MAX), u64::MAX] {
        let result = client
            .prepare_pq_call(call.clone(), signer.descriptor(), &explicit_nonce(nonce))
            .await;
        assert!(matches!(result, Err(ClientError::SigningDisabled { .. })));
    }
    assert!(
        !fake.requests()[start..]
            .iter()
            .any(|r| r.method == "system_accountNextIndex")
    );
    let auto = client
        .prepare_pq_call(call.clone(), signer.descriptor(), &SubmitOptions::default())
        .await
        .unwrap();
    assert_eq!(auto.authority.nonce, 8);
    fake.mutate_state(|s| s.set_nonce(account.clone(), 5));
    let stale = client
        .prepare_pq_call(call, signer.descriptor(), &SubmitOptions::default())
        .await
        .unwrap_err();
    assert!(refusal(stale).contains("already been consumed"));
    assert_eq!(client.nonces().cached(&account).await, None);
    assert!(fake.mutate_state(|s| s.submissions.is_empty()));
}

#[tokio::test]
async fn offline_pair_reuses_one_era_across_finalized_heads() {
    let signer = signer(CRYPTO_MLDSA65_FIXED);
    let (client, fake) = connect(state(&signer, 0, 6)).await;
    let call = remark(&client).await;
    let mut options = explicit_nonce(6);
    options.mortality = Mortality::Mortal(Period::new(4));
    let first = client
        .prepare_pq_call(call.clone(), signer.descriptor(), &options)
        .await
        .unwrap();
    let start = first.era["current"].as_u64().unwrap();
    fake.advance(3).unwrap();
    options.nonce = NoncePolicy::Explicit(7);
    let second = client
        .prepare_pq_call_at(
            call.clone(),
            signer.descriptor(),
            &options,
            start,
            Some(first.era_block_hash),
        )
        .await
        .unwrap();
    assert_eq!(second.authority.nonce, 7);
    assert_ne!(second.authority.block_hash, first.authority.block_hash);
    assert_eq!(second.era, first.era);
    assert_eq!(second.era_block_hash, first.era_block_hash);
    assert_eq!(
        second.included_in_signed_data,
        first.included_in_signed_data
    );
    let unpinned = client
        .prepare_pq_call(call.clone(), signer.descriptor(), &options)
        .await
        .unwrap();
    assert_eq!(unpinned.era["current"], start + 3);
    let parsed = rtao_client::PreparedPqExtrinsic::from_json(&second.to_json().unwrap()).unwrap();
    let runtime = client.refresh_runtime().await.unwrap();
    let proof = rtao_client::sign_prepared_pq(&parsed, &signer, &runtime, first.genesis_hash)
        .await
        .unwrap();
    fake.advance(1).unwrap();
    let expired = client
        .prepare_pq_call_at(call, signer.descriptor(), &options, start, None)
        .await
        .unwrap_err();
    assert!(refusal(expired).contains("expired"));
    let submission = client
        .submit_pq_proof(&parsed, &proof.bytes, &SubmitOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(submission, SubmitFailure::Client(ClientError::SigningDisabled {reason}) if reason.contains("expired"))
    );
    // Moving the displayed start forward by a full period preserves
    // the encoded phase, but the signed birth hash still binds the old era.
    let mut shifted = parsed;
    shifted.era["current"] = json!(start + 4);
    let error = client
        .submit_pq_proof(&shifted, &proof.bytes, &options)
        .await
        .unwrap_err();
    assert!(
        matches!(error, SubmitFailure::Client(ClientError::SigningDisabled {reason}) if reason.contains("does not match"))
    );
    shifted.era["period"] = json!(u64::MAX);
    assert!(shifted.validate().is_err());
    assert_eq!(
        client.nonces().cached(&signer.account().to_string()).await,
        None
    );
    assert!(fake.mutate_state(|s| s.submissions.is_empty()));
}

#[tokio::test]
async fn offline_pin_checks_the_quantized_birth_and_finality() {
    let signer = signer(CRYPTO_MLDSA65_FIXED);
    let (client, fake) = connect(state(&signer, 0, 6)).await;
    let call = remark(&client).await;
    let mut options = explicit_nonce(6);
    options.mortality = Mortality::Mortal(Period::new(8192));
    // An odd height is rounded down to the preceding even birth.
    fake.advance(1).unwrap();
    let start = fake.mutate_state(|s| s.finalized);
    assert_eq!(start % 2, 1);
    let request = client
        .prepare_pq_call_at(call.clone(), signer.descriptor(), &options, start, None)
        .await
        .unwrap();
    assert_eq!(request.era, json!({"period":8192,"current":start}));
    assert_eq!(
        format!("0x{}", hex::encode(request.era_block_hash.0)),
        fake.mutate_state(|s| s.block_hash(start - 1)).unwrap()
    );
    let wrong = client
        .prepare_pq_call_at(
            call.clone(),
            signer.descriptor(),
            &options,
            start,
            Some(request.authority.block_hash),
        )
        .await
        .unwrap_err();
    assert!(refusal(wrong).contains("does not match"));
    // Even if the birth is finalized, an unfinalized start must be rejected.
    fake.mutate_state(|s| s.set_finalized(start - 1)).unwrap();
    let future = client
        .prepare_pq_call_at(call.clone(), signer.descriptor(), &options, start, None)
        .await
        .unwrap_err();
    assert!(refusal(future).contains("not finalized"));
    options.mortality = Mortality::Immortal;
    let immortal = client
        .prepare_pq_call_at(call.clone(), signer.descriptor(), &options, start - 1, None)
        .await
        .unwrap_err();
    assert!(refusal(immortal).contains("requires a mortal period"));
    let automatic = client
        .prepare_pq_call(call, signer.descriptor(), &options)
        .await
        .unwrap();
    assert_eq!(automatic.era, "00");
    assert_eq!(automatic.era_block_hash, automatic.genesis_hash);
    assert!(fake.mutate_state(|s| s.submissions.is_empty()));
}

#[tokio::test]
async fn offline_rotating_key_requires_an_uncontested_current_nonce() {
    let signer = signer(rtao_core::keys::CRYPTO_MLDSA65);
    let (client, fake) = connect(state(&signer, 2, 6)).await;
    let call = remark(&client).await;
    for nonce in [5, 7] {
        let result = client
            .prepare_pq_call(call.clone(), signer.descriptor(), &explicit_nonce(nonce))
            .await;
        assert!(matches!(result, Err(ClientError::SigningDisabled { .. })));
    }
    let current = client
        .prepare_pq_call(call.clone(), signer.descriptor(), &explicit_nonce(6))
        .await
        .unwrap();
    assert_eq!(
        (current.authority.generation, current.authority.nonce),
        (2, 6)
    );
    let account = signer.account().to_string();
    fake.mutate_state(|s| s.set_nonce(account.clone(), 7));
    let error = client
        .prepare_pq_call(call, signer.descriptor(), &explicit_nonce(6))
        .await
        .unwrap_err();
    assert!(refusal(error).contains("pending transaction"));
    assert_eq!(client.nonces().cached(&account).await, None);
    assert!(fake.mutate_state(|s| s.submissions.is_empty()));
}

#[tokio::test]
async fn offline_fixed_key_keeps_the_explicit_nonce_through_attachment() {
    use rtao_client::{PreparedPqExtrinsic, sign_prepared_pq};
    let signer = signer(CRYPTO_MLDSA65_FIXED);
    let (client, fake) = connect(state(&signer, 0, 6)).await;
    let call = remark(&client).await;
    let request = client
        .prepare_pq_call(call, signer.descriptor(), &explicit_nonce(7))
        .await
        .unwrap();
    let parsed = PreparedPqExtrinsic::from_json(&request.to_json().unwrap()).unwrap();
    let runtime = client.refresh_runtime().await.unwrap();
    let proof = sign_prepared_pq(&parsed, &signer, &runtime, request.genesis_hash)
        .await
        .unwrap();
    fake.mutate_state(|s| s.queue_submit(SubmitScript::InBlockThenFinalized { events: json!([]) }));
    client
        .submit_pq_proof(&parsed, &proof.bytes, &SubmitOptions::default())
        .await
        .unwrap();
    let submitted = fake.mutate_state(|s| s.submissions.clone());
    assert_eq!(submitted.len(), 1);
    assert_eq!(decoded_nonce(&runtime, &submitted[0]), 7);

    // A delayed copy must fail locally once the finalized nonce advances.
    fake.mutate_state(|s| {
        s.seed_python(
            "System",
            "Account",
            &[json!(signer.account())],
            json!({"nonce": 8}),
        )
        .unwrap();
    });
    let error = client
        .submit_pq_proof(&parsed, &proof.bytes, &SubmitOptions::default())
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("already been consumed"),
        "{error}"
    );
    assert_eq!(fake.mutate_state(|s| s.submissions.len()), 1);
}
