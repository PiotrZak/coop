//! Store crypto unit tests (no Redis required).

use coop_store::hash_api_key;

#[test]
fn api_key_hash_stable_and_distinct() {
    assert_eq!(
        hash_api_key("operator-demo-key"),
        hash_api_key("operator-demo-key")
    );
    assert_ne!(
        hash_api_key("operator-demo-key"),
        hash_api_key("gateway-service-key")
    );
    assert_eq!(hash_api_key("operator-demo-key").len(), 64);
}
