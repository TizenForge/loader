//! A root shell for native apps on Samsung Tizen TVs, and the root-agent protocol client.
//!
//! [`RootShell`] starts an authenticated root agent on the TV through the SDK appinstall archive path (Tizen 4-9)
//! or the debug menu path (Tizen 10) and keeps a direct loopback connection to it. The coordinator also selects the
//! physical-memory path for firmware in the Vetro physmap allowlist.
//!
//! The agent protocol matches the Samsung TV root agent of `vetro`: the server greets the agent with a nonce, every
//! frame carries an HMAC-SHA256 authenticator, and only an agent that proves a full root identity is accepted. The
//! shared frame format, limits and message parsers are in `tizenforge-root-core::agent`.
//!
//! The caller gives the SDB connection for bootstrap. On a TV, the `loopback` module opens the loopback override
//! and connection that the bootstrap needs.

mod agent;
mod crypto;
mod error;
mod host;
mod payload;
mod platform;
mod preflight;
mod root;
mod vddebug;

pub use error::*;
pub use host::DotnetHost;
pub(crate) use platform::{RootBackend, selected_backend};
pub use root::{RootShell, cleanup_session, start_session_with_key_file};
