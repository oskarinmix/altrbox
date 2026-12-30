use std::{collections::HashMap, time::Duration};

use altrbox_core::{
    error::{AltrboxError, ErrorCode, Result},
    label::clean_label,
    ports::MailSession,
    types::*,
};
use async_imap::{
    Session,
    imap_proto::{AttributeValue, MailboxDatum, NameAttribute, Response, Status},
};
use async_trait::async_trait;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::{
    connect::{COMMAND, DOWNLOAD, command, network},
    parse::{body, flags, message, uid},
    utf7,
};

const HEADERS: &str = concat!(
    "(UID X-GM-MSGID X-GM-LABELS FLAGS INTERNALDATE RFC822.SIZE ",
    "BODY.PEEK[HEADER.FIELDS (FROM SUBJECT DATE LIST-UNSUBSCRIBE ",
    "LIST-UNSUBSCRIBE-POST LIST-ID AUTHENTICATION-RESULTS)])"
);

pub(crate) struct GmailSession<T: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug> {
    pub(crate) inner: Session<T>,
    pub(crate) supports_move: bool,
}

fn uid_set(uids: &[u32]) -> Result<String> {
    let mut uids = uids.to_vec();
    uids.sort_unstable();
    uids.dedup();
    if uids.first() == Some(&0) {
        return Err(AltrboxError::new(ErrorCode::InvalidInput, "The UID must be positive"));
    }
    let mut ranges = Vec::new();
    let mut rest = uids.as_slice();
    while let Some((&first, tail)) = rest.split_first() {
        let consecutive =
            tail.iter().zip(rest).take_while(|(next, prev)| **next - **prev == 1).count();
        let last = rest[consecutive];
        ranges.push(if first == last { first.to_string() } else { format!("{first}:{last}") });
        rest = &rest[consecutive + 1..];
    }
    Ok(ranges.join(","))
}

fn invalid_label() -> AltrboxError {
    AltrboxError::new(ErrorCode::InvalidInput, "Gmail does not allow that label name")
}

/// Last barrier: a system label, which could move the email, never gets past here.
fn label_name(name: &str) -> Result<String> {
    clean_label(name).ok_or_else(invalid_label)
}

impl<T: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug> GmailSession<T> {
    // async-imap 0.12's LIST, SEARCH and FETCH readers skip
    // the tagged status. A failure must not look like an empty mailbox.
    async fn read_command(
        &mut self,
        request: &str,
        duration: Duration,
        receive: impl FnMut(&Response<'_>) -> Result<()> + Send,
    ) -> Result<()> {
        self.try_command(request, duration, receive).await?.map_or(Ok(()), Err)
    }

    /// `Some`: Gmail said no. A dropped connection or an unreadable response is `Err`.
    async fn try_command(
        &mut self,
        request: &str,
        duration: Duration,
        mut receive: impl FnMut(&Response<'_>) -> Result<()> + Send,
    ) -> Result<Option<AltrboxError>> {
        crate::connect::timed(duration, async {
            let tag = self.inner.run_command(request).await.map_err(|_| network())?;
            loop {
                let response =
                    self.inner.read_response().await.map_err(|_| network())?.ok_or_else(network)?;
                match response.parsed() {
                    Response::Done { tag: received, status, outcome } if *received == tag => {
                        return match status {
                            Status::Ok => Ok(None),
                            _ => Ok(Some(crate::connect::classify(
                                async_imap::error::Error::No(format!("{outcome:?}")),
                                false,
                            ))),
                        };
                    }
                    Response::Data { status: Status::Bye, .. } => return Err(network()),
                    response => receive(response)?,
                }
            }
        })
        .await
    }

    async fn fetch<R: Send>(
        &mut self,
        uids: &[u32],
        fields: &str,
        duration: Duration,
        mut parse: impl FnMut(u32, &[AttributeValue<'_>]) -> Result<Option<R>> + Send,
    ) -> Result<Vec<R>> {
        let set = uid_set(uids)?;
        let mut messages = Vec::new();
        if set.is_empty() {
            return Ok(messages);
        }
        self.read_command(&format!("UID FETCH {set} {fields}"), duration, |reply| {
            if let Response::Fetch(_, attrs) = reply
                && let Some(uid) = uid(attrs).filter(|uid| uids.contains(uid))
                && let Some(value) = parse(uid, attrs)?
            {
                messages.push(value);
            }
            Ok(())
        })
        .await?;
        Ok(messages)
    }
}

#[async_trait]
impl<T: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug> MailSession for GmailSession<T> {
    async fn folders(&mut self) -> Result<MailFolders> {
        let mut all_mail = None;
        let mut trash = None;
        self.read_command(r#"LIST "" "*""#, COMMAND, |reply| {
            if let Response::MailboxData(MailboxDatum::List(folder)) = reply
                && !folder.name_attributes.contains(&NameAttribute::NoSelect)
            {
                // SELECT expects the name in the same encoding.
                if folder.name_attributes.contains(&NameAttribute::All) {
                    all_mail = Some(folder.name.to_string());
                }
                if folder.name_attributes.contains(&NameAttribute::Trash) {
                    trash = Some(folder.name.to_string());
                }
            }
            Ok(())
        })
        .await?;
        Ok(MailFolders {
            all_mail: all_mail.ok_or_else(|| {
                AltrboxError::new(
                    ErrorCode::AllMailHidden,
                    "Turn on Show in IMAP for All Mail in Gmail's Labels settings",
                )
            })?,
            trash: trash.ok_or_else(|| {
                AltrboxError::new(ErrorCode::Unsupported, "Gmail does not show the Trash over IMAP")
            })?,
        })
    }

    async fn open_all_mail(&mut self, folder: &str) -> Result<MailboxStatus> {
        let mailbox = command(COMMAND, self.inner.select(folder)).await?;
        Ok(MailboxStatus {
            uid_validity: mailbox.uid_validity.filter(|&uid| uid > 0).ok_or_else(network)?,
            uid_next: mailbox.uid_next.filter(|&uid| uid > 0).ok_or_else(network)?,
            exists: mailbox.exists,
        })
    }

    async fn list_uids(&mut self, first: u32, last: u32) -> Result<Vec<u32>> {
        let first = first.max(1);
        if first > last {
            return Ok(Vec::new());
        }
        let mut uids = Vec::new();
        self.read_command(&format!("UID SEARCH UID {first}:{last}"), COMMAND, |reply| {
            if let Response::MailboxData(MailboxDatum::Search(found)) = reply {
                uids.extend(found.iter().copied().filter(|uid| (first..=last).contains(uid)));
            }
            Ok(())
        })
        .await?;
        uids.sort_unstable();
        uids.dedup();
        Ok(uids)
    }

    async fn fetch_headers(&mut self, uids: &[u32]) -> Result<Vec<RemoteMessage>> {
        self.fetch(uids, HEADERS, DOWNLOAD, message).await
    }

    async fn fetch_flags(&mut self, uids: &[u32]) -> Result<Vec<RemoteFlags>> {
        self.fetch(uids, "(UID X-GM-LABELS FLAGS)", COMMAND, |uid, attrs| Ok(flags(uid, attrs)))
            .await
    }

    async fn categories(&mut self, first: u32, last: u32) -> Result<HashMap<u32, Category>> {
        let first = first.max(1);
        let mut found = HashMap::new();
        if first > last {
            return Ok(found);
        }
        // Gmail does not report these as labels. With two, the least disposable one wins.
        for category in
            [Category::Updates, Category::Forums, Category::Social, Category::Promotions]
        {
            let request =
                format!("UID SEARCH UID {first}:{last} X-GM-RAW \"category:{}\"", category.name());
            let refused = self
                .try_command(&request, DOWNLOAD, |reply| {
                    if let Response::MailboxData(MailboxDatum::Search(uids)) = reply {
                        for uid in uids.iter().filter(|uid| (first..=last).contains(uid)) {
                            found.entry(*uid).or_insert(category);
                        }
                    }
                    Ok(())
                })
                .await?;
            match refused {
                Some(error) if error.code == ErrorCode::Network => {
                    return Err(AltrboxError::new(
                        ErrorCode::Unsupported,
                        "Gmail does not support searching by category",
                    ));
                }
                Some(error) => return Err(error),
                None => {}
            }
        }
        Ok(found)
    }

    async fn fetch_raw(&mut self, uid: u32) -> Result<Vec<u8>> {
        self.fetch(&[uid], "(UID BODY.PEEK[])", DOWNLOAD, |_, attrs| Ok(body(attrs)))
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| {
                AltrboxError::new(ErrorCode::NotFound, "The email is no longer available")
            })
    }

    async fn set_seen(&mut self, uids: &[u32], seen: bool) -> Result<()> {
        let set = uid_set(uids)?;
        if set.is_empty() {
            return Ok(());
        }
        let sign = if seen { '+' } else { '-' };
        command(
            COMMAND,
            self.inner
                .run_command_and_check_ok(format!("UID STORE {set} {sign}FLAGS.SILENT (\\Seen)")),
        )
        .await
    }

    async fn set_in_inbox(&mut self, uids: &[u32], in_inbox: bool) -> Result<()> {
        let set = uid_set(uids)?;
        if set.is_empty() {
            return Ok(());
        }
        let sign = if in_inbox { '+' } else { '-' };
        let request = format!(r"UID STORE {set} {sign}X-GM-LABELS (\Inbox)");
        self.read_command(&request, COMMAND, |_| Ok(())).await
    }

    async fn move_to_trash(&mut self, uids: &[u32], trash: &str) -> Result<()> {
        let set = uid_set(uids)?;
        if set.is_empty() {
            return Ok(());
        }
        if !self.supports_move {
            return Err(AltrboxError::new(
                ErrorCode::Unsupported,
                "Gmail does not support UID MOVE",
            ));
        }
        command(COMMAND, self.inner.uid_mv(set, trash)).await
    }

    async fn labels(&mut self) -> Result<Vec<String>> {
        let mut labels = Vec::new();
        self.read_command(r#"LIST "" "*""#, COMMAND, |reply| {
            if let Response::MailboxData(MailboxDatum::List(folder)) = reply
                && !folder.name_attributes.contains(&NameAttribute::NoSelect)
                // `imap-proto` keeps the backslashes that escape the quotes.
                && let Some(name) = utf7::decode(&folder.name.replace("\\\"", "\""))
                && clean_label(&name).as_ref() == Some(&name)
            {
                labels.push(name);
            }
            Ok(())
        })
        .await?;
        Ok(labels)
    }

    async fn create_label(&mut self, name: &str) -> Result<()> {
        let name = label_name(name)?;
        crate::connect::timed(COMMAND, async {
            match self.inner.create(utf7::encode(&name)).await {
                Err(error @ async_imap::error::Error::No(_)) => {
                    let error = crate::connect::classify(error, false);
                    Err(if error.code == ErrorCode::Network { invalid_label() } else { error })
                }
                other => other.map_err(|error| crate::connect::classify(error, false)),
            }
        })
        .await
    }

    async fn add_label(&mut self, uids: &[u32], name: &str) -> Result<()> {
        let name = utf7::encode(&label_name(name)?).replace('"', "\\\"");
        let set = uid_set(uids)?;
        if set.is_empty() {
            return Ok(());
        }
        let request = format!("UID STORE {set} +X-GM-LABELS (\"{name}\")");
        self.read_command(&request, COMMAND, |_| Ok(())).await
    }
}
