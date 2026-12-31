//! Performance with 50,000 messages. `list_senders` times are enforced in `--release`.

use std::time::{Duration, Instant};

use altrbox_core::store_contract::{message, new_account};
use altrbox_core::{
    Category, GroupBy, MailScope, SenderQuery, SenderSort, Store, SyncState, TrashScope,
    TrashSelection, TrashTarget,
};
use altrbox_store::SqliteStore;

fn query(group_by: GroupBy, search: Option<&str>) -> SenderQuery {
    SenderQuery {
        account_ids: None,
        group_by,
        inbox_only: false,
        category: None,
        since: None,
        search: search.map(str::to_owned),
        suggested: false,
        sort: SenderSort::Count,
        descending: true,
        offset: 0,
        limit: 100,
    }
}

#[test]
fn fifty_thousand_messages_stay_responsive() {
    let store = SqliteStore::open_in_memory().unwrap();
    let one = store.add_account(&new_account("uno@gmail.com")).unwrap().id;
    let two = store.add_account(&new_account("dos@gmail.com")).unwrap().id;

    let mut batch_one = Vec::with_capacity(25_000);
    let mut batch_two = Vec::with_capacity(25_000);
    for i in 0..25_000 {
        let sender = i % 1_000;
        batch_one.push(message(
            (i + 1) as u32,
            &format!("s{sender}@dom{}.com", sender % 200),
            "Asunto",
            i as i64,
        ));
        batch_two.push(message(
            (i + 1) as u32,
            &format!("s{}@dom{}.com", 1_000 + sender, sender % 200),
            "Asunto",
            i as i64,
        ));
    }

    let save_started = Instant::now();
    for chunk in batch_one.chunks(500) {
        store
            .save_batch(
                one,
                chunk,
                &SyncState {
                    uid_validity: Some(1),
                    highest_uid: chunk.last().map(|m| m.uid),
                    lowest_uid: Some(1),
                    backfill_done: false,
                    last_sync_at: Some(1),
                },
            )
            .unwrap();
    }
    let save_500 = {
        let started = Instant::now();
        store
            .save_batch(
                two,
                &batch_two[..500],
                &SyncState { uid_validity: Some(1), highest_uid: Some(500), ..Default::default() },
            )
            .unwrap();
        started.elapsed()
    };
    for chunk in batch_two[500..].chunks(500) {
        store
            .save_batch(
                two,
                chunk,
                &SyncState {
                    uid_validity: Some(1),
                    highest_uid: chunk.last().map(|m| m.uid),
                    lowest_uid: Some(1),
                    backfill_done: true,
                    last_sync_at: Some(1),
                },
            )
            .unwrap();
    }
    let save_all = save_started.elapsed();

    let measure = |label: &str, q: SenderQuery| {
        let started = Instant::now();
        let page = store.list_senders(&q).unwrap();
        let elapsed = started.elapsed();
        eprintln!(
            "{label}: {elapsed:?} ({} groups, {} messages)",
            page.total_groups, page.total_messages
        );
        (page, elapsed)
    };

    let (by_address, address_time) = measure("list_senders address", query(GroupBy::Address, None));
    let (_by_domain, domain_time) = measure("list_senders domain", query(GroupBy::Domain, None));
    let (_by_search, search_time) =
        measure("list_senders search", query(GroupBy::Address, Some("s12@")));

    assert_eq!(by_address.total_messages, 50_000);
    assert_eq!(by_address.total_groups, 2_000);

    let keys: Vec<String> = (0..400).map(|i| format!("s{i}@dom{}.com", i % 200)).collect();
    let selection = TrashSelection {
        account_ids: None,
        inbox_only: false,
        category: None,
        since: None,
        search: None,
        target: TrashTarget::Senders {
            group_by: GroupBy::Address,
            keys,
            scope: TrashScope::All,
            include_flagged: true,
            picked: vec![],
        },
    };
    let trash_started = Instant::now();
    let targets = store.select_trash_targets(&selection).unwrap();
    let trash_time = trash_started.elapsed();
    eprintln!("select_trash_targets: {trash_time:?} ({} messages)", targets.messages.len());
    eprintln!("save_batch 500: {save_500:?}");
    eprintln!("save_batch 50,000: {save_all:?}");
    assert_eq!(targets.messages.len(), 10_000);

    let scope = MailScope {
        account_ids: Some(vec![one, two]),
        inbox_only: true,
        category: None,
        since: None,
    };
    let mut scopes = vec![scope.clone()];
    scopes.extend(
        [24_000, 23_000, 21_000, 17_000]
            .map(|since| MailScope { since: Some(since), ..scope.clone() }),
    );
    scopes.push(scope.clone());
    scopes.extend(
        [
            Category::Primary,
            Category::Social,
            Category::Promotions,
            Category::Updates,
            Category::Forums,
        ]
        .map(|category| MailScope { category: Some(category), ..scope.clone() }),
    );
    let started = Instant::now();
    let counts = store.count_messages(&scopes).unwrap();
    let count_time = started.elapsed();
    eprintln!("count_messages (11 scopes): {count_time:?}");
    assert_eq!(counts, [50_000, 2_000, 4_000, 8_000, 16_000, 50_000, 0, 0, 0, 0, 0]);
    // The debug build is several times slower, and shared CI machines slower still: there it only
    // guards against a query that stops using its index.
    let limit = Duration::from_millis(if cfg!(debug_assertions) { 1_500 } else { 200 });
    assert!(count_time < limit, "count_messages took {count_time:?}");

    if !cfg!(debug_assertions) {
        assert!(address_time < limit, "list_senders by address took {address_time:?}");
        assert!(domain_time < limit, "list_senders by domain took {domain_time:?}");
        assert!(search_time < limit, "list_senders with search took {search_time:?}");
    }
}
