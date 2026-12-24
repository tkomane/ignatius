// Modified by Ignatius to retain RowDescription identity and the command tag, and to
// read transaction status.
use crate::client::{InnerClient, Responses};
use crate::codec::FrontendMessage;
use crate::connection::RequestMessages;
use crate::query::extract_row_affected;
use crate::{Error, SimpleQueryMessage, SimpleQueryRow};
use bytes::Bytes;
use fallible_iterator::FallibleIterator;
use futures_util::Stream;
use log::debug;
use pin_project_lite::pin_project;
use postgres_protocol::message::backend::Message;
use postgres_protocol::message::frontend;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, ready};

/// Information about a column of a single query row.
#[derive(Debug)]
pub struct SimpleColumn {
    name: String,
    table_oid: u32,
    column_id: i16,
    type_oid: u32,
    type_modifier: i32,
}

impl SimpleColumn {
    /// Returns the name of the column.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the OID of the underlying table, if identified by the server.
    pub fn table_oid(&self) -> Option<u32> {
        (self.table_oid != 0).then_some(self.table_oid)
    }

    /// Returns the attribute number in the underlying table, if identified by the server.
    pub fn column_id(&self) -> Option<i16> {
        (self.column_id != 0).then_some(self.column_id)
    }

    /// Returns the OID of the column's data type.
    pub fn type_oid(&self) -> u32 {
        self.type_oid
    }

    /// Returns the type-specific modifier of the column.
    pub fn type_modifier(&self) -> i32 {
        self.type_modifier
    }
}

/// The backend's transaction state from a ReadyForQuery response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransactionStatus {
    /// The backend is idle outside a transaction block.
    Idle,
    /// The transaction block is open and can accept statements.
    InTransaction,
    /// The transaction block must be rolled back before ordinary statements can run.
    FailedTransaction,
}

pub async fn simple_query(client: &InnerClient, query: &str) -> Result<SimpleQueryStream, Error> {
    debug!("executing simple query: {query}");

    let buf = encode(client, query)?;
    let responses = client.send(RequestMessages::Single(FrontendMessage::Raw(buf)))?;

    Ok(SimpleQueryStream {
        responses,
        columns: None,
        command_tag: None,
        transaction_status: None,
    })
}

pub async fn batch_execute(client: &InnerClient, query: &str) -> Result<(), Error> {
    debug!("executing statement batch: {query}");

    let buf = encode(client, query)?;
    let mut responses = client.send(RequestMessages::Single(FrontendMessage::Raw(buf)))?;

    loop {
        match responses.next().await? {
            Message::ReadyForQuery(_) => return Ok(()),
            Message::CommandComplete(_)
            | Message::EmptyQueryResponse
            | Message::RowDescription(_)
            | Message::DataRow(_) => {}
            _ => return Err(Error::unexpected_message()),
        }
    }
}

pub async fn transaction_status(client: &InnerClient) -> Result<TransactionStatus, Error> {
    let buf = encode(client, "")?;
    let mut responses = client.send(RequestMessages::Single(FrontendMessage::Raw(buf)))?;
    if !matches!(responses.next().await?, Message::EmptyQueryResponse) {
        return Err(Error::unexpected_message());
    }
    let Message::ReadyForQuery(body) = responses.next().await? else {
        return Err(Error::unexpected_message());
    };
    read_status(body.status())
}

fn read_status(status: u8) -> Result<TransactionStatus, Error> {
    match status {
        b'I' => Ok(TransactionStatus::Idle),
        b'T' => Ok(TransactionStatus::InTransaction),
        b'E' => Ok(TransactionStatus::FailedTransaction),
        _ => Err(Error::unexpected_message()),
    }
}

fn encode(client: &InnerClient, query: &str) -> Result<Bytes, Error> {
    client.with_buf(|buf| {
        frontend::query(query, buf).map_err(Error::encode)?;
        Ok(buf.split().freeze())
    })
}

pin_project! {
    /// A stream of simple query results.
    #[project(!Unpin)]
    pub struct SimpleQueryStream {
        responses: Responses,
        columns: Option<Arc<[SimpleColumn]>>,
        command_tag: Option<String>,
        transaction_status: Option<TransactionStatus>,
    }
}

impl SimpleQueryStream {
    /// Returns the tag of the last command that completed, such as `INSERT 0 3`.
    pub fn command_tag(&self) -> Option<&str> {
        self.command_tag.as_deref()
    }

    /// Returns the state that the query left the backend in, once the stream has ended.
    pub fn transaction_status(&self) -> Option<TransactionStatus> {
        self.transaction_status
    }
}

impl Stream for SimpleQueryStream {
    type Item = Result<SimpleQueryMessage, Error>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.project();
        match ready!(this.responses.poll_next(cx)?) {
            Message::CommandComplete(body) => {
                let rows = extract_row_affected(&body)?;
                *this.command_tag = Some(body.tag().map_err(Error::parse)?.to_owned());
                Poll::Ready(Some(Ok(SimpleQueryMessage::CommandComplete(rows))))
            }
            Message::EmptyQueryResponse => {
                Poll::Ready(Some(Ok(SimpleQueryMessage::CommandComplete(0))))
            }
            Message::RowDescription(body) => {
                let columns: Arc<[SimpleColumn]> = body
                    .fields()
                    .map(|field| {
                        Ok(SimpleColumn {
                            name: field.name().to_string(),
                            table_oid: field.table_oid(),
                            column_id: field.column_id(),
                            type_oid: field.type_oid(),
                            type_modifier: field.type_modifier(),
                        })
                    })
                    .collect::<Vec<_>>()
                    .map_err(Error::parse)?
                    .into();

                *this.columns = Some(columns.clone());
                Poll::Ready(Some(Ok(SimpleQueryMessage::RowDescription(columns))))
            }
            Message::DataRow(body) => {
                let row = match &this.columns {
                    Some(columns) => SimpleQueryRow::new(columns.clone(), body)?,
                    None => return Poll::Ready(Some(Err(Error::unexpected_message()))),
                };
                Poll::Ready(Some(Ok(SimpleQueryMessage::Row(row))))
            }
            Message::ReadyForQuery(body) => {
                *this.transaction_status = Some(read_status(body.status())?);
                Poll::Ready(None)
            }
            _ => Poll::Ready(Some(Err(Error::unexpected_message()))),
        }
    }
}
