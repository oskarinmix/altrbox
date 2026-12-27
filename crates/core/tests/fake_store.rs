#![cfg(feature = "fakes")]

use grust_core::{fakes::FakeStore, store_contract};

#[test]
fn fake_store_meets_the_contract() {
    store_contract::run_all(&|| Box::new(FakeStore::default()));
}
