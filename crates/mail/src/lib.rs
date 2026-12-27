//! Conexión IMAP de Grust con Gmail.

mod connect;
mod parse;
mod session;

pub use connect::GmailConnector;

#[cfg(test)]
#[path = "../tests/support/imap.rs"]
mod tests;
