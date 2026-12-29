use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::*;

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
    pub async fn add_label(&self, request: LabelRequest) -> Result<u32> {
        let name = label::clean_label(&request.label)
            .ok_or_else(|| error(ErrorCode::InvalidInput, "Ese nombre de etiqueta no vale"))?;
        let rows = self.rows_to_label(request.clone(), None).await?;
        let accounts: BTreeSet<_> = rows.iter().map(|row| row.account_id).collect();
        let mut labeled = 0;
        for account in accounts {
            let locks = self.locks(account).await;
            let _session = locks.session.lock().await;
            let result = self.label_account(&request, account, &name).await;
            self.note_auth(account, result.as_ref().err().map(|err| err.code)).await;
            labeled += result?;
        }
        Ok(labeled)
    }

    async fn label_account(
        &self,
        request: &LabelRequest,
        account: AccountId,
        name: &str,
    ) -> Result<u32> {
        let (mut session, _, mailbox) = self.connect(account).await?;
        self.check_epoch(account, mailbox.uid_validity).await?;
        // Se leen ya con el turno de la cuenta: antes, sus UID podían ser de otro buzón.
        let rows = self.rows_to_label(request.clone(), Some(account)).await?;
        if rows.is_empty() {
            return Ok(0);
        }
        let existing = session
            .labels()
            .await?
            .into_iter()
            .find(|label| label.to_lowercase() == name.to_lowercase());
        let name = match existing {
            Some(existing) => existing,
            None => {
                session.create_label(name).await?;
                name.to_owned()
            }
        };
        let uids: Vec<_> = rows.iter().map(|row| row.uid).collect();
        for chunk in uids.chunks(self.inner.config.move_chunk) {
            if self.stopped() {
                return Err(error(ErrorCode::Network, "La app se está cerrando"));
            }
            session.add_label(chunk, &name).await?;
        }
        Ok(rows.len() as u32)
    }

    async fn rows_to_label(
        &self,
        request: LabelRequest,
        account: Option<AccountId>,
    ) -> Result<Vec<MessageRow>> {
        self.store(move |store| {
            let page = store.list_messages(&MessageQuery {
                account_ids: account.map(|id| vec![id]).or(request.account_ids),
                group_by: GroupBy::Address,
                key: None,
                inbox_only: request.inbox_only,
                category: request.category,
                since: request.since,
                search: request.search,
                offset: 0,
                limit: u32::MAX,
            })?;
            let mut rows = page.messages;
            match request.target {
                LabelTarget::Messages { ids } => {
                    let ids: HashSet<_> = ids.into_iter().collect();
                    rows.retain(|row| ids.contains(&row.id));
                }
                LabelTarget::Senders { group_by, keys } => {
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
