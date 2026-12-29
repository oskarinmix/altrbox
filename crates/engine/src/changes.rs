use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::*;

enum Change {
    Label(String),
    Seen(bool),
}

impl Engine {
    /// Etiquetas del usuario en esas cuentas. Si alguna cuenta falla, las de las demás.
    pub async fn list_labels(&self, account_ids: Option<Vec<AccountId>>) -> Result<Vec<String>> {
        let mut workers = tokio::task::JoinSet::new();
        for account in self.list_accounts().await? {
            if account_ids.as_ref().is_none_or(|ids| ids.contains(&account.id)) {
                let engine = self.clone();
                workers.spawn(async move {
                    let locks = engine.locks(account.id).await;
                    let _session = locks.session.lock().await;
                    engine.connect(account.id).await?.0.labels().await
                });
            }
        }
        // Gmail no distingue mayúsculas entre etiquetas.
        let mut names = BTreeMap::new();
        let mut answered = false;
        let mut failure = None;
        while let Some(result) = workers.join_next().await {
            match result {
                Ok(Ok(labels)) => {
                    answered = true;
                    for name in labels {
                        names.entry(name.to_lowercase()).or_insert(name);
                    }
                }
                Ok(Err(err)) => failure = Some(err),
                Err(_) => failure = Some(error(ErrorCode::Internal, "Falló la lista de etiquetas")),
            }
        }
        match failure {
            Some(err) if !answered => Err(err),
            _ => Ok(names.into_values().collect()),
        }
    }

    /// Añade la etiqueta en Gmail, creándola si no existe. Repetirlo no duplica nada.
    /// Devuelve cuántos correos se etiquetaron.
    pub async fn add_label(&self, selection: MessageSelection, label: &str) -> Result<u32> {
        let name = label::clean_label(label)
            .ok_or_else(|| error(ErrorCode::InvalidInput, "Ese nombre de etiqueta no vale"))?;
        self.change(selection, Change::Label(name)).await
    }

    /// Marca en Gmail como leídos o no leídos, estuvieran como estuvieran.
    /// Devuelve cuántos correos se marcaron.
    pub async fn set_seen(&self, selection: MessageSelection, seen: bool) -> Result<u32> {
        let result = self.change(selection, Change::Seen(seen)).await;
        // También si falla: puede haberse quedado a medias.
        self.emit(EngineEvent::SendersChanged);
        result
    }

    async fn change(&self, selection: MessageSelection, change: Change) -> Result<u32> {
        let rows = self.selected_rows(selection.clone(), None).await?;
        let accounts: BTreeSet<_> = rows.iter().map(|row| row.account_id).collect();
        let mut changed = 0;
        for account in accounts {
            let locks = self.locks(account).await;
            let _session = locks.session.lock().await;
            let result = self.change_account(&selection, account, &change).await;
            self.note_auth(account, result.as_ref().err().map(|err| err.code)).await;
            changed += result?;
        }
        Ok(changed)
    }

    async fn change_account(
        &self,
        selection: &MessageSelection,
        account: AccountId,
        change: &Change,
    ) -> Result<u32> {
        let (mut session, _, mailbox) = self.connect(account).await?;
        self.check_epoch(account, mailbox.uid_validity).await?;
        // Se leen ya con el turno de la cuenta: antes, sus UID podían ser de otro buzón.
        let rows = self.selected_rows(selection.clone(), Some(account)).await?;
        if rows.is_empty() {
            return Ok(0);
        }
        let change = match change {
            Change::Seen(seen) => Change::Seen(*seen),
            Change::Label(name) => {
                let labels = session.labels().await?;
                match labels.into_iter().find(|it| it.to_lowercase() == name.to_lowercase()) {
                    Some(existing) => Change::Label(existing),
                    None => {
                        session.create_label(name).await?;
                        Change::Label(name.clone())
                    }
                }
            }
        };
        for chunk in rows.chunks(self.inner.config.move_chunk) {
            if self.stopped() {
                return Err(error(ErrorCode::Network, "La app se está cerrando"));
            }
            let uids: Vec<_> = chunk.iter().map(|row| row.uid).collect();
            match &change {
                Change::Label(name) => session.add_label(&uids, name).await?,
                Change::Seen(seen) => {
                    let seen = *seen;
                    session.set_seen(&uids, seen).await?;
                    let ids: Vec<_> = chunk.iter().map(|row| row.id).collect();
                    self.store(move |store| store.set_seen(&ids, seen)).await?;
                }
            }
        }
        Ok(rows.len() as u32)
    }

    async fn selected_rows(
        &self,
        selection: MessageSelection,
        account: Option<AccountId>,
    ) -> Result<Vec<MessageRow>> {
        self.store(move |store| {
            let page = store.list_messages(&MessageQuery {
                account_ids: account.map(|id| vec![id]).or(selection.account_ids),
                group_by: GroupBy::Address,
                key: None,
                inbox_only: selection.inbox_only,
                category: selection.category,
                since: selection.since,
                search: selection.search,
                offset: 0,
                limit: u32::MAX,
            })?;
            let mut rows = page.messages;
            match selection.target {
                SelectionTarget::Messages { ids } => {
                    let ids: HashSet<_> = ids.into_iter().collect();
                    rows.retain(|row| ids.contains(&row.id));
                }
                SelectionTarget::Senders { group_by, keys } => {
                    let keys: HashSet<_> = keys.into_iter().collect();
                    rows.retain(|row| match group_by {
                        GroupBy::Address => keys.contains(&row.address),
                        GroupBy::Domain => keys.contains(&sender::domain_key(&row.address)),
                    });
                }
            }
            Ok(rows)
        })
        .await
    }
}
