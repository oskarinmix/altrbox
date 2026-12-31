//! Behavior required of any `Store`. `FakeStore` and the SQLite version pass it.

use std::collections::HashMap;

use crate::{ErrorCode, ports::Store, types::*};

pub fn message(uid: u32, from: &str, subject: &str, date: i64) -> RemoteMessage {
    RemoteMessage {
        uid,
        gmail_id: u64::MAX - u64::from(uid),
        from_name: Some(format!("Nombre {from}")),
        from_address: from.into(),
        subject: subject.into(),
        date,
        size: 100,
        seen: false,
        flagged: false,
        in_inbox: true,
        outgoing: false,
        unsubscribe: None,
    }
}

pub fn new_account(email: &str) -> NewAccount {
    NewAccount {
        email: email.into(),
        host: "imap.gmail.com".into(),
        port: 993,
        folders: MailFolders { all_mail: "[Gmail]/Todos".into(), trash: "[Gmail]/Papelera".into() },
    }
}

pub fn senders(group_by: GroupBy) -> SenderQuery {
    SenderQuery {
        account_ids: None,
        group_by,
        inbox_only: false,
        category: None,
        since: None,
        search: None,
        suggested: false,
        sort: SenderSort::Count,
        descending: true,
        offset: 0,
        limit: 100,
    }
}

pub fn trash(keys: &[&str], scope: TrashScope) -> TrashSelection {
    TrashSelection {
        account_ids: None,
        inbox_only: false,
        category: None,
        since: None,
        search: None,
        target: TrashTarget::Senders {
            group_by: GroupBy::Address,
            keys: keys.iter().map(|k| k.to_string()).collect(),
            scope,
            include_flagged: false,
            picked: vec![],
        },
    }
}

fn uids(store: &dyn Store, selection: &TrashSelection) -> Vec<u32> {
    store.select_trash_targets(selection).unwrap().messages.iter().map(|m| m.uid).collect()
}

fn total(store: &dyn Store) -> u32 {
    store.list_senders(&senders(GroupBy::Address)).unwrap().total_messages
}

/// Account 1: 1–3 from a@tienda.com, 4 from b@tienda.com (archived). Account 2:
/// 1 from a@tienda.com.
fn seed(store: &dyn Store) -> (AccountId, AccountId) {
    let one = store.add_account(&new_account("uno@gmail.com")).unwrap().id;
    let two = store.add_account(&new_account("dos@gmail.com")).unwrap().id;
    let mut archived = message(4, "b@tienda.com", "Tu pedido 9", 40);
    archived.in_inbox = false;
    archived.seen = true;
    let batch = [
        message(1, "A@Tienda.com", "Rebajas", 10),
        message(2, "a@tienda.com", "Novedades", 20),
        message(3, "a@tienda.com", "Último día", 30),
        archived,
    ];
    let state = SyncState { uid_validity: Some(7), highest_uid: Some(4), ..Default::default() };
    store.save_batch(one, &batch, &state).unwrap();
    store.save_batch(two, &[message(1, "a@tienda.com", "Hola", 50)], &state).unwrap();
    (one, two)
}

fn operation(store: &dyn Store, selection: &TrashSelection) -> (Operation, Vec<MessageId>) {
    let ids: Vec<_> =
        store.select_trash_targets(selection).unwrap().messages.iter().map(|m| m.id).collect();
    let new = NewOperation {
        message_ids: ids.clone(),
        include_flagged: selection.includes_flagged(),
        created_at: 100,
        execute_after: 110,
    };
    (store.create_operation(&new).unwrap(), ids)
}

type Case = (&'static str, fn(&dyn Store));

/// `make` returns an empty store each time.
pub fn run_all(make: &dyn Fn() -> Box<dyn Store>) {
    let cases: &[Case] = &[
        ("cuentas", accounts),
        ("grouping", grouping),
        ("search, sorting and pages", search_sort_and_paging),
        ("repeated batches and sent mail", batches),
        ("changes and missing mail", flags_and_missing),
        ("trash selection", trash_selection),
        ("full operation", operation_lifecycle),
        ("check before running", ineligible_items),
        ("account reset and removal", reset_and_remove),
        ("bajas", unsubscribes),
        ("contenido", bodies),
        ("identifiers never reused", ids_are_never_reused),
        ("same date", same_date_keeps_arrival_order),
        ("since a date", since_a_date),
        ("no domain", addresses_without_domain),
        ("message search", message_search),
        ("categories", categories),
        ("pinned senders", pinned_senders),
        ("sugerencias", suggestions),
        ("contadores", counts),
        ("archivar", archiving),
        ("saved rules", saved_rules),
        ("rule queue", queue_for_rules),
    ];
    for (name, case) in cases {
        println!("contract: {name}");
        case(make().as_ref());
    }
}

/// The search works the same for the list and the trash: only what is found gets sent.
fn message_search(store: &dyn Store) {
    seed(store);
    let words = |text: &str, exclude| Some(MessageSearch { text: text.into(), exclude });
    let list = |key: Option<&str>, search| -> Vec<String> {
        let query = MessageQuery {
            account_ids: None,
            group_by: GroupBy::Domain,
            key: key.map(Into::into),
            inbox_only: false,
            category: None,
            since: None,
            search,
            offset: 0,
            limit: 10,
        };
        let page = store.list_messages(&query).unwrap();
        assert_eq!(page.total as usize, page.messages.len());
        page.messages.into_iter().map(|m| m.subject).collect()
    };
    let found = |key, text| list(key, words(text, false));
    assert_eq!(found(Some("tienda.com"), " ÚLTIMO "), ["Último día"]);
    assert_eq!(found(None, "ultimo"), ["Último día"]);
    assert_eq!(found(None, "b@tienda pedido"), ["Tu pedido 9"]);
    assert_eq!(found(Some("tienda.com"), "nombre").len(), 5);
    assert_eq!(found(Some("tienda.com"), "  ").len(), 5);
    assert!(found(Some("otra.com"), "último").is_empty());
    assert!(found(None, "último pedido").is_empty());

    // The reverse: exactly those the normal search leaves out.
    let others = |key, text| list(key, words(text, true));
    let rest = others(Some("tienda.com"), "ULTIMO");
    assert_eq!(rest.len(), 4);
    assert!(!rest.contains(&"Último día".to_owned()));
    assert_eq!(others(Some("tienda.com"), "último pedido").len(), 5);
    assert!(others(Some("tienda.com"), "nombre").is_empty());
    assert_eq!(others(Some("tienda.com"), "  ").len(), 5);

    let selection = |scope| TrashSelection {
        search: words("re", false),
        ..trash(&["a@tienda.com", "b@tienda.com"], scope)
    };
    // "Rebajas" by the subject; the rest by "Nombre".
    assert_eq!(uids(store, &selection(TrashScope::All)).len(), 5);
    let only = TrashSelection { search: words("rebajas", false), ..selection(TrashScope::All) };
    assert_eq!(uids(store, &only), [1]);
    let others = TrashSelection { search: words("rebajas", true), ..selection(TrashScope::All) };
    let targets = store.select_trash_targets(&others).unwrap().messages;
    assert_eq!(targets.len(), 4);
    assert!(targets.iter().all(|m| !m.subject.contains("Rebajas")));
}

/// The category limits lists and trash. Unclassified, a message shows in none.
fn categories(store: &dyn Store) {
    let (one, _) = seed(store);
    let total = |category| {
        let query = SenderQuery { category, ..senders(GroupBy::Domain) };
        let listed = store.list_senders(&query).unwrap().total_messages;
        let messages = MessageQuery {
            account_ids: None,
            group_by: GroupBy::Address,
            key: None,
            inbox_only: false,
            category,
            since: None,
            search: None,
            offset: 0,
            limit: 100,
        };
        assert_eq!(store.list_messages(&messages).unwrap().total, listed);
        listed
    };
    let all = total(None);
    assert_eq!(total(Some(Category::Primary)), 0);

    let found = HashMap::from([(1, Category::Promotions)]);
    let changed = store.set_categories(one, 1, 100, &found).unwrap();
    assert_eq!(store.set_categories(one, 1, 100, &found).unwrap(), 0);
    assert_eq!(total(Some(Category::Promotions)), 1);
    assert_eq!(total(Some(Category::Primary)), changed - 1);
    assert_eq!(total(None), all);

    let everyone = trash(&["a@tienda.com", "b@tienda.com"], TrashScope::All);
    let promotions = TrashSelection { category: Some(Category::Promotions), ..everyone };
    let chosen = store.select_trash_targets(&promotions).unwrap().messages;
    assert_eq!(chosen.iter().map(|m| (m.account_id, m.uid)).collect::<Vec<_>>(), [(one, 1)]);

    // Saving the message again keeps its category; outside the range nothing is touched.
    let again = [message(1, "a@tienda.com", "Rebajas", 10)];
    store.save_batch(one, &again, &SyncState::default()).unwrap();
    assert_eq!(total(Some(Category::Promotions)), 1);
    assert_eq!(store.set_categories(one, 2, 100, &HashMap::new()).unwrap(), 0);
    assert_eq!(total(Some(Category::Promotions)), 1);
}

/// Addresses without a domain are grouped but not expanded: their key would be ambiguous.
fn addresses_without_domain(store: &dyn Store) {
    let account = store.add_account(&new_account("uno@gmail.com")).unwrap().id;
    let batch = [message(1, "", "Hola", 1), message(2, "roto", "Hola", 2)];
    store.save_batch(account, &batch, &SyncState::default()).unwrap();
    let page = store.list_senders(&senders(GroupBy::Domain)).unwrap();
    assert_eq!((page.groups.len(), page.groups[0].count), (1, 2));
    assert!(page.groups[0].subgroups.is_empty());
}

/// The date limit applies to lists and trash: older mail is neither counted nor touched.
fn since_a_date(store: &dyn Store) {
    let (one, _) = seed(store);
    let since = Some(30);
    let page = store.list_senders(&SenderQuery { since, ..senders(GroupBy::Address) }).unwrap();
    let counts: Vec<_> = page.groups.iter().map(|g| (g.key.as_str(), g.count)).collect();
    assert_eq!(counts, [("a@tienda.com", 2), ("b@tienda.com", 1)]);
    assert_eq!((page.total_groups, page.total_messages), (2, 3));
    let page = store.list_senders(&SenderQuery { since, ..senders(GroupBy::Domain) }).unwrap();
    assert_eq!(page.groups[0].count, 3);
    assert_eq!(page.groups[0].subgroups.iter().map(|g| g.count).collect::<Vec<_>>(), [2, 1]);

    // No key: those of all senders, newest to oldest.
    let all = MessageQuery {
        account_ids: None,
        group_by: GroupBy::Domain,
        key: None,
        inbox_only: false,
        category: None,
        since,
        search: None,
        offset: 0,
        limit: 10,
    };
    let dates = |query: &MessageQuery| -> Vec<i64> {
        store.list_messages(query).unwrap().messages.iter().map(|m| m.date).collect()
    };
    assert_eq!(dates(&all), [50, 40, 30]);
    assert_eq!(dates(&MessageQuery { inbox_only: true, ..all.clone() }), [50, 30]);
    assert_eq!(dates(&MessageQuery { since: None, ..all.clone() }).len(), 5);
    assert_eq!(dates(&MessageQuery { key: Some("tienda.com".into()), ..all }), [50, 40, 30]);

    let selection = |scope| TrashSelection {
        since,
        account_ids: Some(vec![one]),
        ..trash(&["a@tienda.com"], scope)
    };
    assert_eq!(uids(store, &selection(TrashScope::All)), [3]);
    // The scope applies within the limit.
    assert!(uids(store, &selection(TrashScope::KeepLatest { count: 1 })).is_empty());
}

/// The scan saves the new ones first: on equal dates the UID decides, not the save order.
fn same_date_keeps_arrival_order(store: &dyn Store) {
    let account = store.add_account(&new_account("uno@gmail.com")).unwrap().id;
    let state = SyncState::default();
    for uid in [3, 1, 2] {
        store.save_batch(account, &[message(uid, "a@tienda.com", "Hola", 5)], &state).unwrap();
    }
    assert_eq!(uids(store, &trash(&["a@tienda.com"], TrashScope::KeepLatest { count: 1 })), [2, 1]);
}

/// A preview stores identifiers: if they were reused, another message would be moved.
fn ids_are_never_reused(store: &dyn Store) {
    let (one, two) = seed(store);
    let ids = |store: &dyn Store| -> Vec<MessageId> {
        let selection = trash(&["a@tienda.com", "b@tienda.com"], TrashScope::All);
        store.select_trash_targets(&selection).unwrap().messages.iter().map(|m| m.id).collect()
    };
    let mut old = ids(store);
    store.reset_account(one).unwrap();
    store.reset_account(two).unwrap();
    let state = SyncState::default();
    store.save_batch(one, &[message(9, "a@tienda.com", "Otro", 1)], &state).unwrap();
    let new = ids(store);
    assert!(new.iter().all(|id| !old.contains(id)), "{new:?} repeats {old:?}");
    old.extend(new);
    store.remove_missing(one, 1, 9, &[]).unwrap();
    store.save_batch(one, &[message(10, "a@tienda.com", "Otro", 1)], &state).unwrap();
    assert!(ids(store).iter().all(|id| !old.contains(id)));
    store.remove_account(two).unwrap();
    assert!(store.add_account(&new_account("tres@gmail.com")).unwrap().id > two);
}

fn accounts(store: &dyn Store) {
    let account = store.add_account(&new_account("uno@gmail.com")).unwrap();
    assert_eq!(account.status, AccountStatus::Ok);
    assert_eq!(account.folders.as_ref().unwrap().trash, "[Gmail]/Papelera");
    let repeated = store.add_account(&new_account("uno@gmail.com")).unwrap_err();
    assert_eq!(repeated.code, ErrorCode::AlreadyExists);
    store.set_account_status(account.id, AccountStatus::NeedsReconnect).unwrap();
    assert_eq!(store.list_accounts().unwrap()[0].status, AccountStatus::NeedsReconnect);
    assert_eq!(store.account(999).unwrap_err().code, ErrorCode::NotFound);
    assert_eq!(store.sync_state(account.id).unwrap(), SyncState::default());
}

fn grouping(store: &dyn Store) {
    let (one, two) = seed(store);
    let page = store.list_senders(&senders(GroupBy::Address)).unwrap();
    assert_eq!((page.total_groups, page.total_messages), (2, 5));
    let a = &page.groups[0];
    assert_eq!((a.key.as_str(), a.count, a.unread, a.size_bytes), ("a@tienda.com", 4, 4, 400));
    assert_eq!((a.last_date, a.transactional), (50, false));
    assert_eq!(
        a.per_account,
        [AccountCount { account_id: one, count: 3 }, AccountCount { account_id: two, count: 1 }]
    );
    assert_eq!((page.groups[1].unread, page.groups[1].transactional), (0, true));

    let page = store.list_senders(&senders(GroupBy::Domain)).unwrap();
    assert_eq!(page.total_groups, 1);
    assert_eq!(page.groups[0].key, "tienda.com");
    assert_eq!(page.groups[0].addresses, ["a@tienda.com", "b@tienda.com"]);
    // The subgroups are the same groups as when grouping by address, in the same order.
    let by_address = store.list_senders(&senders(GroupBy::Address)).unwrap().groups;
    assert!(by_address.iter().all(|g| g.subgroups.is_empty()));
    assert_eq!(page.groups[0].subgroups, by_address);
    let ascending = SenderQuery { descending: false, ..senders(GroupBy::Domain) };
    let page = store.list_senders(&ascending).unwrap();
    assert_eq!(page.groups[0].subgroups[0].key, "b@tienda.com");

    // Neither a single address nor personal mail forms subgroups.
    let batch = [
        message(5, "ana@gmail.com", "x", 1),
        message(6, "luis@gmail.com", "x", 1),
        message(7, "solo@uno.com", "x", 1),
        message(8, "x@mail.uno.net", "x", 1),
        message(9, "y@uno.net", "x", 1),
    ];
    let three = store.add_account(&new_account("tres@gmail.com")).unwrap().id;
    store.save_batch(three, &batch, &SyncState::default()).unwrap();
    let only = SenderQuery { account_ids: Some(vec![three]), ..senders(GroupBy::Domain) };
    let nested: Vec<_> = store
        .list_senders(&only)
        .unwrap()
        .groups
        .into_iter()
        .map(|g| (g.key, g.subgroups.len()))
        .collect();
    let expected = [("uno.net", 2), ("ana@gmail.com", 0), ("luis@gmail.com", 0), ("uno.com", 0)];
    assert_eq!(nested, expected.map(|(key, count)| (key.to_owned(), count)));
    store.remove_account(three).unwrap();

    let inbox = SenderQuery { inbox_only: true, ..senders(GroupBy::Address) };
    assert_eq!(store.list_senders(&inbox).unwrap().total_messages, 4);
    let second = SenderQuery { account_ids: Some(vec![two]), ..senders(GroupBy::Address) };
    assert_eq!(store.list_senders(&second).unwrap().total_messages, 1);

    store.save_batch(two, &[message(2, "roto", "x", 1)], &SyncState::default()).unwrap();
    let page = store.list_senders(&second).unwrap();
    assert!(page.groups.iter().any(|g| g.key.is_empty() && g.count == 1));
}

fn search_sort_and_paging(store: &dyn Store) {
    seed(store);
    let base = senders(GroupBy::Address);
    let keys = |q: &SenderQuery| -> Vec<String> {
        store.list_senders(q).unwrap().groups.into_iter().map(|g| g.key).collect()
    };
    assert_eq!(
        keys(&SenderQuery { search: Some(" B@TIEN ".into()), ..base.clone() }),
        ["b@tienda.com"]
    );
    // `%` and `_` are text, not wildcards.
    assert!(keys(&SenderQuery { search: Some("%".into()), ..base.clone() }).is_empty());
    assert!(keys(&SenderQuery { search: Some("a_tienda".into()), ..base.clone() }).is_empty());
    let by_name = SenderQuery { sort: SenderSort::Name, descending: false, ..base.clone() };
    assert_eq!(keys(&by_name), ["a@tienda.com", "b@tienda.com"]);
    let second = SenderQuery { offset: 1, limit: 1, ..by_name };
    assert_eq!(keys(&second), ["b@tienda.com"]);
    assert_eq!(store.list_senders(&second).unwrap().total_groups, 2);

    let messages = MessageQuery {
        account_ids: None,
        group_by: GroupBy::Address,
        key: Some("a@tienda.com".into()),
        inbox_only: false,
        category: None,
        since: None,
        search: None,
        offset: 1,
        limit: 2,
    };
    let page = store.list_messages(&messages).unwrap();
    assert_eq!(page.total, 4);
    assert_eq!(page.messages.iter().map(|m| m.date).collect::<Vec<_>>(), [30, 20]);
}

fn batches(store: &dyn Store) {
    let (one, _) = seed(store);
    let before = store.list_messages(&MessageQuery {
        account_ids: Some(vec![one]),
        group_by: GroupBy::Address,
        key: Some("b@tienda.com".into()),
        inbox_only: false,
        category: None,
        since: None,
        search: None,
        offset: 0,
        limit: 10,
    });
    let id = before.unwrap().messages[0].id;
    let mut sent = message(9, "uno@gmail.com", "Enviado", 90);
    sent.outgoing = true;
    let state = SyncState {
        uid_validity: Some(7),
        highest_uid: Some(9),
        lowest_uid: Some(1),
        backfill_done: true,
        last_sync_at: Some(123),
    };
    store.save_batch(one, &[message(4, "b@tienda.com", "Cambiado", 40), sent], &state).unwrap();
    assert_eq!(total(store), 5);
    assert_eq!(store.message(id).unwrap().subject, "Cambiado");
    assert_eq!(store.sync_state(one).unwrap(), state);
}

fn flags_and_missing(store: &dyn Store) {
    let (one, two) = seed(store);
    let flags = RemoteFlags { uid: 1, seen: true, flagged: true, in_inbox: false, outgoing: false };
    assert_eq!(store.update_flags(one, &[flags]).unwrap(), 1);
    // Repeating it changes nothing.
    assert_eq!(store.update_flags(one, &[flags]).unwrap(), 0);
    let unread = store.list_senders(&senders(GroupBy::Address)).unwrap().groups[0].unread;
    assert_eq!(unread, 3);
    // Outside the range nothing is touched.
    assert_eq!(store.remove_missing(one, 2, 3, &[2]).unwrap(), 1);
    assert_eq!(total(store), 4);
    assert_eq!(store.remove_missing(two, 1, 10, &[]).unwrap(), 1);
    assert_eq!(total(store), 3);
    // One that turns out to be sent leaves the list.
    let sent = RemoteFlags { outgoing: true, ..flags };
    assert_eq!(store.update_flags(one, &[sent]).unwrap(), 1);
    assert_eq!(total(store), 2);
}

/// Pinned ones go first in any order, also within their domain.
fn pinned_senders(store: &dyn Store) {
    let (one, _) = seed(store);
    store.save_batch(one, &[message(9, "c@otra.com", "Hola", 60)], &SyncState::default()).unwrap();
    let keys = |by, descending| -> Vec<String> {
        let page = store.list_senders(&SenderQuery { descending, ..senders(by) }).unwrap();
        page.groups.into_iter().map(|g| g.key).collect()
    };
    store.set_pinned("b@tienda.com", true).unwrap();
    store.set_pinned("b@tienda.com", true).unwrap();
    assert_eq!(keys(GroupBy::Address, true), ["b@tienda.com", "a@tienda.com", "c@otra.com"]);
    assert_eq!(keys(GroupBy::Address, false), ["b@tienda.com", "c@otra.com", "a@tienda.com"]);

    store.set_pinned("otra.com", true).unwrap();
    let page = store.list_senders(&senders(GroupBy::Domain)).unwrap();
    let pins: Vec<_> = page.groups.iter().map(|g| (g.key.as_str(), g.pinned)).collect();
    assert_eq!(pins, [("otra.com", true), ("tienda.com", false)]);
    let inside: Vec<_> = page.groups[1].subgroups.iter().map(|g| g.key.as_str()).collect();
    assert_eq!(inside, ["b@tienda.com", "a@tienda.com"]);

    store.set_pinned("b@tienda.com", false).unwrap();
    assert_eq!(keys(GroupBy::Address, true)[0], "a@tienda.com");
}

fn trash_selection(store: &dyn Store) {
    let (one, _) = seed(store);
    let a = &["a@tienda.com"];
    assert_eq!(uids(store, &trash(a, TrashScope::All)), [1, 3, 2, 1]);
    assert_eq!(uids(store, &trash(a, TrashScope::KeepLatest { count: 3 })), [1]);
    assert_eq!(uids(store, &trash(a, TrashScope::OlderThan { date: 30 })), [2, 1]);
    let only_one = TrashSelection { account_ids: Some(vec![one]), ..trash(a, TrashScope::All) };
    assert_eq!(uids(store, &only_one), [3, 2, 1]);
    assert!(uids(store, &trash(&[], TrashScope::All)).is_empty());

    store
        .update_flags(
            one,
            &[RemoteFlags { uid: 3, seen: true, flagged: true, in_inbox: true, outgoing: false }],
        )
        .unwrap();
    let targets = store.select_trash_targets(&only_one).unwrap();
    assert_eq!((targets.messages.len(), targets.skipped_flagged), (2, 1));

    let flagged = store
        .list_messages(&MessageQuery {
            account_ids: Some(vec![one]),
            group_by: GroupBy::Address,
            key: Some(a[0].into()),
            inbox_only: false,
            category: None,
            since: None,
            search: None,
            offset: 0,
            limit: 1,
        })
        .unwrap()
        .messages[0]
        .id;
    let picked = TrashSelection {
        account_ids: None,
        inbox_only: false,
        category: None,
        since: None,
        search: None,
        target: TrashTarget::Messages { ids: vec![flagged] },
    };
    assert_eq!(uids(store, &picked), [3]);

    // Whole senders plus emails of another picked one by one: those ignore scope and star.
    let mut both = trash(&["b@tienda.com"], TrashScope::OlderThan { date: 0 });
    let TrashTarget::Senders { picked: extra, .. } = &mut both.target else { unreachable!() };
    extra.push(flagged);
    assert_eq!(uids(store, &both), [3]);
    let TrashTarget::Senders { scope, .. } = &mut both.target else { unreachable!() };
    *scope = TrashScope::All;
    let targets = store.select_trash_targets(&both).unwrap();
    let mut chosen: Vec<_> = targets.messages.iter().map(|m| m.uid).collect();
    chosen.sort_unstable();
    assert_eq!((chosen, targets.skipped_flagged), (vec![3, 4], 0));

    store.set_protected(&["a@tienda.com".into()], true).unwrap();
    let targets = store.select_trash_targets(&picked).unwrap();
    assert_eq!((targets.messages.len(), targets.skipped_protected), (0, 1));
    assert!(store.list_senders(&senders(GroupBy::Address)).unwrap().groups[0].protected);
}

fn operation_lifecycle(store: &dyn Store) {
    use OperationState::*;
    seed(store);
    let all_a = trash(&["a@tienda.com"], TrashScope::All);
    let (op, ids) = operation(store, &all_a);
    assert_eq!((op.state, op.total, op.execute_after), (Waiting, 4, 110));
    // Waiting: hidden and cannot be picked again.
    assert_eq!(total(store), 1);
    assert!(uids(store, &all_a).is_empty());

    assert!(store.transition_operation(op.id, &[Waiting], Undone, None).unwrap());
    assert!(!store.transition_operation(op.id, &[Waiting], Running, None).unwrap());
    assert_eq!(store.operation(op.id).unwrap().state, Undone);
    assert_eq!(total(store), 5);

    let (op, _) = operation(store, &all_a);
    assert!(store.transition_operation(op.id, &[Waiting], Running, None).unwrap());
    store.finish_items(op.id, &ids[..3], ItemState::Moved).unwrap();
    store.finish_items(op.id, &ids[3..], ItemState::Failed).unwrap();
    store.transition_operation(op.id, &[Running], Partial, Some("network")).unwrap();
    let saved = store.operation(op.id).unwrap();
    assert_eq!((saved.moved, saved.failed, saved.error.as_deref()), (3, 1, Some("network")));
    assert_eq!(store.message(ids[0]).unwrap_err().code, ErrorCode::NotFound);
    // The failed one shows again.
    assert_eq!(total(store), 2);
    assert!(store.pending_items(op.id).unwrap().is_empty());

    assert_eq!(store.retry_failed_items(op.id).unwrap(), 1);
    assert_eq!(store.pending_items(op.id).unwrap()[0].message_id, ids[3]);
    assert_eq!(store.list_operations(&[Partial]).unwrap().len(), 1);
    assert!(store.list_operations(&[Waiting, Running]).unwrap().is_empty());
}

fn ineligible_items(store: &dyn Store) {
    let (one, _) = seed(store);
    let selection = trash(&["a@tienda.com", "b@tienda.com"], TrashScope::All);
    let (op, _) = operation(store, &selection);
    store.set_protected(&["b@tienda.com".into()], true).unwrap();
    store
        .update_flags(
            one,
            &[RemoteFlags { uid: 1, seen: true, flagged: true, in_inbox: true, outgoing: false }],
        )
        .unwrap();
    assert_eq!(store.skip_ineligible_items(op.id).unwrap(), 2);
    assert_eq!(store.pending_items(op.id).unwrap().len(), 3);
    assert_eq!(store.operation(op.id).unwrap().skipped, 2);
    assert_eq!(total(store), 2);
}

fn reset_and_remove(store: &dyn Store) {
    let (one, two) = seed(store);
    let (both, _) = operation(store, &trash(&["a@tienda.com"], TrashScope::All));
    let (only_one, _) = operation(store, &trash(&["b@tienda.com"], TrashScope::All));
    let mut affected = store.reset_account(one).unwrap();
    affected.sort();
    assert_eq!(affected, [both.id, only_one.id]);
    // The other account's message stays pending.
    assert_eq!(store.operation(both.id).unwrap().state, OperationState::Waiting);
    assert_eq!(store.operation(only_one.id).unwrap().state, OperationState::Cancelled);
    assert_eq!(store.pending_items(both.id).unwrap().len(), 1);
    assert_eq!(store.sync_state(one).unwrap(), SyncState::default());
    assert_eq!(store.account(one).unwrap().id, one);

    assert_eq!(store.remove_account(two).unwrap(), [both.id]);
    assert_eq!(store.operation(both.id).unwrap().state, OperationState::Cancelled);
    assert_eq!(store.list_accounts().unwrap().len(), 1);
    assert_eq!(total(store), 0);
}

fn unsubscribes(store: &dyn Store) {
    let (one, two) = seed(store);
    let with = |uid, date, link: &str| RemoteMessage {
        unsubscribe: Some(UnsubscribeHeaders {
            list_unsubscribe: link.into(),
            list_unsubscribe_post: Some("List-Unsubscribe=One-Click".into()),
            dkim_pass: true,
        }),
        ..message(uid, "a@tienda.com", "Oferta", date)
    };
    let batch = [with(20, 200, "<https://t.co/nuevo>"), with(19, 190, "<https://t.co/viejo>")];
    store.save_batch(one, &batch, &SyncState::default()).unwrap();
    let keys = ["tienda.com".to_string()];
    let found = store.unsubscribe_sources(None, GroupBy::Domain, &keys).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].account_id, found[0].address.as_str()), (one, "a@tienda.com"));
    assert_eq!(found[0].headers, batch[0].unsubscribe.clone().unwrap());
    assert!(store.unsubscribe_sources(Some(&[two]), GroupBy::Domain, &keys).unwrap().is_empty());

    let mut result = UnsubscribeResult {
        account_id: one,
        address: "a@tienda.com".into(),
        outcome: UnsubscribeOutcome::Failed { code: ErrorCode::Network },
    };
    let group = || store.list_senders(&senders(GroupBy::Address)).unwrap().groups[0].clone();
    store.record_unsubscribe(&result, 500).unwrap();
    assert_eq!((group().can_unsubscribe, group().unsubscribe_requested_at), (true, None));
    result.outcome = UnsubscribeOutcome::Requested;
    store.record_unsubscribe(&result, 600).unwrap();
    assert_eq!(group().unsubscribe_requested_at, Some(600));
}

fn bodies(store: &dyn Store) {
    seed(store);
    let id =
        store.select_trash_targets(&trash(&["b@tienda.com"], TrashScope::All)).unwrap().messages[0]
            .id;
    assert_eq!(store.body(id).unwrap(), None);
    let body = RenderedMessage {
        html: "<p>ñ</p>".into(),
        remote_images: vec!["https://t.co/a.png".into()],
        attachments: vec![AttachmentInfo {
            name: "a.pdf".into(),
            mime: "application/pdf".into(),
            size: 5,
        }],
    };
    store.put_body(id, &body).unwrap();
    assert_eq!(store.body(id).unwrap(), Some(body));
    let other =
        store.select_trash_targets(&trash(&["a@tienda.com"], TrashScope::All)).unwrap().messages[0]
            .id;
    let before = store.message(other).unwrap().seen;
    // Those that no longer exist are skipped.
    store.set_seen(&[id, i64::MAX], true).unwrap();
    assert!(store.message(id).unwrap().seen);
    store.set_seen(&[id], false).unwrap();
    store.set_seen(&[], true).unwrap();
    assert!(!store.message(id).unwrap().seen);
    assert_eq!(store.message(other).unwrap().seen, before);
}

fn suggestions(store: &dyn Store) {
    let account = store.add_account(&new_account("uno@gmail.com")).unwrap().id;
    let mut batch = Vec::new();
    // Ten of each. Opened: 1 of the forgotten ones and 2 of the read ones.
    let senders_of = ["olvidado@a.com", "leido@b.com", "fijado@c.com", "protegido@d.com", ""];
    for (n, from) in senders_of.into_iter().enumerate() {
        for i in 0..10 {
            let mut mail = message(n as u32 * 10 + i + 1, from, "Hola", 1);
            mail.seen = i < if from == "leido@b.com" { 2 } else { 1 };
            batch.push(mail);
        }
    }
    batch.extend((60..64).map(|uid| message(uid, "pocos@e.com", "Hola", 1)));
    store.save_batch(account, &batch, &SyncState::default()).unwrap();
    store.set_pinned("fijado@c.com", true).unwrap();
    store.set_protected(&["protegido@d.com".into()], true).unwrap();
    let query = SenderQuery { suggested: true, ..senders(GroupBy::Address) };
    let page = store.list_senders(&query).unwrap();
    assert_eq!((page.total_groups, page.total_messages), (1, 10));
    assert_eq!(page.groups[0].key, "olvidado@a.com");
    let query = SenderQuery { suggested: true, ..senders(GroupBy::Domain) };
    assert_eq!(store.list_senders(&query).unwrap().groups[0].key, "a.com");
}

fn counts(store: &dyn Store) {
    let (one, _) = seed(store);
    let all = MailScope { account_ids: None, inbox_only: false, category: None, since: None };
    let promotions = HashMap::from([(1, Category::Promotions), (2, Category::Promotions)]);
    store.set_categories(one, 1, 4, &promotions).unwrap();
    let scopes = [
        all.clone(),
        MailScope { inbox_only: true, ..all.clone() },
        MailScope { since: Some(30), ..all.clone() },
        MailScope { since: Some(30), inbox_only: true, ..all.clone() },
        MailScope { category: Some(Category::Promotions), ..all.clone() },
        MailScope { category: Some(Category::Promotions), since: Some(20), ..all.clone() },
        MailScope { account_ids: Some(vec![one]), ..all.clone() },
        MailScope { account_ids: Some(vec![]), ..all.clone() },
    ];
    assert_eq!(store.count_messages(&scopes).unwrap(), [5, 4, 3, 2, 2, 1, 4, 0]);
    assert!(store.count_messages(&[]).unwrap().is_empty());
    // What is on its way to the trash does not count.
    operation(store, &trash(&["b@tienda.com"], TrashScope::All));
    assert_eq!(store.count_messages(&[all]).unwrap(), [4]);
}

fn archiving(store: &dyn Store) {
    seed(store);
    let inbox = SenderQuery { inbox_only: true, ..senders(GroupBy::Address) };
    let total = || store.list_senders(&inbox).unwrap().total_messages;
    let ids: Vec<_> = store
        .select_trash_targets(&trash(&["a@tienda.com"], TrashScope::All))
        .unwrap()
        .messages
        .iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(total(), 4);
    store.set_in_inbox(&[ids[0], ids[1], i64::MAX], false).unwrap();
    store.set_in_inbox(&[], false).unwrap();
    assert_eq!(total(), 2);
    assert!(!store.message(ids[0]).unwrap().in_inbox);
    store.set_in_inbox(&ids[..1], true).unwrap();
    assert_eq!(total(), 3);
}

fn rule(sender: &str) -> RuleDraft {
    RuleDraft {
        enabled: true,
        senders: vec![sender.into()],
        search: Some(MessageSearch { text: "año".into(), exclude: true }),
        action: RuleAction::Organize {
            label: Some("Bancos".into()),
            archive: true,
            mark_seen: false,
        },
    }
}

fn saved_rules(store: &dyn Store) {
    assert!(store.list_rules().unwrap().is_empty());
    let first = store.save_rule(None, &rule("a.com")).unwrap();
    let second = store.save_rule(None, &rule("b.com")).unwrap();
    assert_eq!((first.applied, &first.draft), (0, &rule("a.com")));
    store.finish_rules(&[], &[(first.id, 3), (second.id + 100, 1)]).unwrap();
    store.finish_rules(&[], &[(first.id, 2)]).unwrap();
    let changed = RuleDraft {
        enabled: false,
        senders: vec![],
        search: None,
        action: RuleAction::Trash { keep_transactional: true },
    };
    let saved = store.save_rule(Some(first.id), &changed).unwrap();
    assert_eq!(saved, Rule { id: first.id, applied: 5, draft: changed.clone() });
    assert_eq!(store.list_rules().unwrap(), [saved, second.clone()]);
    store.delete_rule(first.id).unwrap();
    store.delete_rule(first.id).unwrap();
    assert_eq!(store.save_rule(Some(first.id), &changed).unwrap_err().code, ErrorCode::NotFound);
    assert_eq!(store.list_rules().unwrap(), [second]);
}

fn queue_for_rules(store: &dyn Store) {
    let (one, two) = seed(store);
    let queue = |account| -> Vec<u32> {
        store.rule_queue(account).unwrap().iter().map(|m| m.uid).collect()
    };
    // The first scan brings no new arrivals.
    assert!(queue(one).is_empty());
    let mut state = store.sync_state(one).unwrap();
    state.backfill_done = true;
    let mut sent = message(7, "yo@gmail.com", "Hola", 70);
    sent.outgoing = true;
    let new = [
        message(4, "b@tienda.com", "Tu pedido 9", 40),
        message(5, "a@tienda.com", "Cinco", 50),
        message(6, "a@tienda.com", "Seis", 60),
        sent,
    ];
    store.save_batch(one, &new, &state).unwrap();
    assert_eq!(queue(one), [6, 5]);
    assert!(queue(two).is_empty());
    let ids: Vec<_> = store.rule_queue(one).unwrap().iter().map(|m| m.id).collect();
    store.finish_rules(&[ids[1], i64::MAX], &[]).unwrap();
    assert_eq!(queue(one), [6]);
    // Saving them again does not put them back in the queue.
    store.save_batch(one, &new, &state).unwrap();
    assert_eq!(queue(one), [6]);

    // What is on its way to the trash waits for no rule.
    let new = NewOperation {
        message_ids: ids,
        include_flagged: true,
        created_at: 100,
        execute_after: 110,
    };
    let operation = store.create_operation(&new).unwrap();
    assert!(queue(one).is_empty());
    store.finish_items(operation.id, &new.message_ids, ItemState::Moved).unwrap();

    // Rescued from the trash: Gmail gives them another UID, but the same identifier.
    let rescued = |uid: u32, old: u32| {
        let mut mail = message(uid, "a@tienda.com", "Rescatado", 60);
        mail.gmail_id = message(old, "", "", 0).gmail_id;
        mail
    };
    store.save_batch(one, &[rescued(8, 6), message(9, "a@tienda.com", "9", 90)], &state).unwrap();
    assert_eq!(queue(one), [9]);
    store.reset_account(one).unwrap();
    assert!(queue(one).is_empty());
    store.save_batch(one, &[rescued(3, 5), message(9, "a@tienda.com", "9", 90)], &state).unwrap();
    assert_eq!(queue(one), [9]);
}
