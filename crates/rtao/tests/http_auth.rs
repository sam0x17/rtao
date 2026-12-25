// Derived from RaoFoundation/subtensor sdk/python/bittensor/http_auth.py @ b6a81d144078eac18bd25c3af7cb31579bb670f3 (Apache-2.0); modified by rtao.
//! `prepare_signer` reads a hashed hotkey's finalized generation (D-153).
#![cfg(feature = "http-auth")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use rtao::{
    client::{Client, ClientConfig, Network},
    http_auth::{PreparedHttpSigner, prepare_signer},
};
use rtao_core::keys::{CRYPTO_HASHED, CRYPTO_HASHED_ED25519, CRYPTO_MLDSA65_FIXED, Keypair};
use rtao_primitives::{AccountId, CryptoType, receiving::descriptor_value};
use rtao_signer::{AuthoritySigner, KeypairAuthoritySigner, KeypairSigner, Signer};
use rtao_testkit::{FakeChain, FakeState, Reply, rpc::RpcClient};
use serde_json::json;

async fn connect(state: FakeState) -> Client {
    connect_with_chain(state).await.0
}

async fn connect_with_chain(state: FakeState) -> (Client, FakeChain) {
    let mut config = ClientConfig::new(Network::resolve_with("local", |_| None).unwrap()).unwrap();
    config.track_heads = false;
    config.runtime_cache_dir = None;
    config.config_store = None;
    let chain = FakeChain::from_state(state);
    let client = Client::from_rpc(RpcClient::new(chain.clone()), config)
        .await
        .unwrap();
    (client, chain)
}

fn registered(signer: &KeypairAuthoritySigner, generation: u64) -> FakeState {
    let mut state = FakeState::default();
    state
        .seed_python(
            "HashedAccounts",
            "Accounts",
            &[json!(AuthoritySigner::account(signer).to_string())],
            json!({
                "descriptor": descriptor_value(signer.descriptor()).unwrap(),
                "generation": generation,
                "commitment": format!("0x{}", signer.commitment(generation).unwrap().iter().map(|byte| format!("{byte:02x}")).collect::<String>()),
            }),
        )
        .unwrap();
    state
}

#[tokio::test]
async fn hashed_hotkeys_sign_at_their_finalized_generation_only() {
    let classical: Arc<dyn Signer> =
        Arc::new(KeypairSigner::from_seed(&[1; 32], rtao_primitives::CryptoType::Sr25519).unwrap());
    let client = connect(FakeState::default()).await;
    assert!(matches!(
        prepare_signer(&client, classical).await.unwrap(),
        PreparedHttpSigner::Classical(_)
    ));
    let hashed =
        KeypairAuthoritySigner::new(Keypair::from_seed(&[2; 32], CRYPTO_HASHED).unwrap()).unwrap();
    // Unregistered: refused.
    let error = prepare_signer(&client, Arc::new(hashed.clone()))
        .await
        .err()
        .expect("unregistered");
    assert!(error.to_string().contains("not registered"), "{error}");
    // Generation zero not yet retired: refused.
    let client = connect(registered(&hashed, 0)).await;
    let error = prepare_signer(&client, Arc::new(hashed.clone()))
        .await
        .err()
        .expect("generation zero");
    assert!(error.to_string().contains("generation zero"), "{error}");
    let client = connect(registered(&hashed, 3)).await;
    match prepare_signer(&client, Arc::new(hashed)).await.unwrap() {
        PreparedHttpSigner::Hashed(signer) => assert_eq!(signer.generation(), 3),
        PreparedHttpSigner::Classical(_) => panic!("hashed signer prepared as classical"),
    }
    // Post-quantum HTTP signing is not supported.
    let pq =
        KeypairAuthoritySigner::new(Keypair::from_seed(&[4; 32], CRYPTO_MLDSA65_FIXED).unwrap())
            .unwrap();
    assert!(prepare_signer(&client, Arc::new(pq)).await.is_err());
}

struct SwitchingSigner {
    keys: [KeypairAuthoritySigner; 2],
    switched: AtomicBool,
    rotate_on_sign: AtomicBool,
}

impl SwitchingSigner {
    fn current(&self) -> &KeypairAuthoritySigner {
        &self.keys[usize::from(self.switched.load(Ordering::SeqCst))]
    }
}

impl AuthoritySigner for SwitchingSigner {
    fn account(&self) -> AccountId {
        AuthoritySigner::account(self.current())
    }

    fn authority_type(&self) -> rtao_primitives::AuthorityType {
        self.current().authority_type()
    }

    fn descriptor(&self) -> &[u8] {
        self.current().descriptor()
    }

    fn commitment(&self, generation: u64) -> Result<Vec<u8>, rtao_signer::SignerError> {
        self.current().commitment(generation)
    }

    fn sign_authorization<'a>(
        &'a self,
        request: &'a rtao_signer::AuthorizationRequest<'a>,
    ) -> rtao_signer::BoxFuture<'a, Result<rtao_signer::AuthorizationProof, rtao_signer::SignerError>>
    {
        self.current().sign_authorization(request)
    }

    fn sign_message<'a>(
        &'a self,
        generation: u64,
        message: &'a [u8],
    ) -> rtao_signer::BoxFuture<'a, Result<Vec<u8>, rtao_signer::SignerError>> {
        Box::pin(async move {
            let signature = self.current().sign_message(generation, message).await?;
            if self.rotate_on_sign.swap(false, Ordering::SeqCst) {
                self.switched.store(true, Ordering::SeqCst);
            }
            Ok(signature)
        })
    }
}

impl Signer for SwitchingSigner {
    fn account(&self) -> AccountId {
        AuthoritySigner::account(self.current())
    }

    fn crypto_type(&self) -> CryptoType {
        self.current().crypto_type()
    }

    fn authority(&self) -> Option<&dyn AuthoritySigner> {
        Some(self)
    }

    fn sign<'a>(
        &'a self,
        request: &'a rtao_signer::SigningRequest<'a>,
    ) -> rtao_signer::BoxFuture<'a, Result<rtao_signer::MultiSignature, rtao_signer::SignerError>>
    {
        self.current().sign(request)
    }
}

#[tokio::test]
async fn prepared_http_signers_cannot_reuse_retirement_for_a_changed_identity() {
    for replacement in [CRYPTO_HASHED, CRYPTO_HASHED_ED25519] {
        check_changed_identity(replacement).await;
    }
}

async fn check_changed_identity(replacement: u8) {
    use http::Method;

    let signer = Arc::new(SwitchingSigner {
        keys: [
            KeypairAuthoritySigner::new(Keypair::from_seed(&[2; 32], CRYPTO_HASHED).unwrap())
                .unwrap(),
            KeypairAuthoritySigner::new(Keypair::from_seed(&[3; 32], replacement).unwrap())
                .unwrap(),
        ],
        switched: AtomicBool::new(false),
        rotate_on_sign: AtomicBool::new(false),
    });
    let original = &signer.keys[0];
    let account = AuthoritySigner::account(original);
    let (client, chain) = connect_with_chain(registered(original, 2)).await;
    let prepared = prepare_signer(&client, signer.clone()).await.unwrap();
    let receiver = AccountId([8; 32]);
    #[cfg(feature = "btauth-client")]
    let signed_client = {
        let signed =
            rtao::btauth::client::SignedClient::with_clock(signer.clone(), Arc::new(FixedClock))
                .unwrap();
        signed.prepare_hashed(2).unwrap();
        signed.ready().unwrap();
        signed
    };

    prepared
        .sign(
            &Method::POST,
            "/generate",
            b"body",
            Some(&receiver),
            &FixedClock,
        )
        .await
        .unwrap();
    // Changing the identity before the signer returns must discard the result.
    signer.rotate_on_sign.store(true, Ordering::SeqCst);
    let changed = prepared
        .sign(
            &Method::POST,
            "/generate",
            b"body",
            Some(&receiver),
            &FixedClock,
        )
        .await
        .unwrap_err();
    assert!(changed.to_string().contains("identity changed"));
    assert!(signer.switched.load(Ordering::SeqCst));
    assert_eq!(prepared.account(), account);
    let error = prepared
        .sign(
            &Method::POST,
            "/generate",
            b"body",
            Some(&receiver),
            &FixedClock,
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("identity changed"));
    #[cfg(feature = "btauth-client")]
    {
        let other = signed_client.clone();
        assert!(other.ready().is_err());
        let refused = other
            .request(
                Method::POST,
                "http://127.0.0.1:1/generate".parse().unwrap(),
                &receiver,
            )
            .send()
            .await
            .unwrap_err();
        assert!(matches!(
            refused,
            rtao::btauth::client::ClientError::Auth(_)
        ));
        assert!(
            other
                .prepare_hashed_for(2, account, original.descriptor())
                .is_err()
        );
        assert_eq!(signed_client.hashed_generation(), None);
        assert!(signed_client.ready().is_err());
        // Rebinding to independently checked data at the same generation succeeds.
        let replacement = &signer.keys[1];
        let replacement_account = AuthoritySigner::account(replacement);
        assert!(
            other
                .prepare_hashed_for(2, replacement_account, original.descriptor())
                .is_err()
        );
        other
            .prepare_hashed_for(2, replacement_account, replacement.descriptor())
            .unwrap();
        signed_client.ready().unwrap();
        assert_eq!(signed_client.hashed_generation(), Some(2));
    }

    // The wrapper can also replace its identity between the start and end of
    // the finalized read. The result must still belong to the first key.
    signer.switched.store(false, Ordering::SeqCst);
    let changed = signer.clone();
    chain.mutate_state(|state| {
        state.set_handler("chain_getFinalizedHead", move |state, _| {
            changed.switched.store(true, Ordering::SeqCst);
            Reply::result(json!(state.block_hash(state.finalized)))
        });
    });
    let error = prepare_signer(&client, signer.clone())
        .await
        .err()
        .expect("identity changed during preparation");
    assert!(error.to_string().contains("identity changed"), "{error}");
    client.close().await;
}

const NOW: u64 = 1_752_076_800_000_000_000;
struct FixedClock;
impl rtao::btauth::Clock for FixedClock {
    fn now_ns(&self) -> Result<u64, rtao::btauth::ClockError> {
        Ok(NOW)
    }
}
