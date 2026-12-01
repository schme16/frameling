//! The network under sharing and live review: iroh (QUIC, hole punching, relays), chosen over libp2p because it dials a person by a
//! public key, finds the way there itself (direct if it can, through a relay if it must), keeps everything encrypted end to end, and
//! comes with relays and an address service already running. The one choice that touches privacy and cost is [`Network`].
//!
//! How a code finds a person: the first two words of the code are turned into a key (`endpoint_key`), the sender's endpoint IS that
//! key, and the receiver dials that key's public half. Anyone can work out the key from the two meeting words, which is exactly as
//! public as the meeting place was on the peer network; it is the last two words (the password handshake in `proto.rs`) that keep the
//! drawing private. The connection's own TLS secrets are exported (RFC 5705) and the handshake is bound to them.

use crate::proto::Channel;
use anyhow::{Context, Result, anyhow};
use iroh::address_lookup::{MemoryLookup, PkarrPublisher, PkarrResolver};
use iroh::endpoint::{Connection, RecvStream, SendStream, presets};
use iroh::{Endpoint, EndpointAddr, RelayMap, RelayMode, RelayUrl, SecretKey};
use sha2::{Digest, Sha256};
use std::pin::Pin;
use std::task::{Context as Cx, Poll};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

pub const ALPN_SHARE: &[u8] = b"frameling/share/1";
pub const ALPN_REVIEW: &[u8] = b"frameling/review/1";

/// Whose servers carry a code. One setting, kept in the preferences as one line (see [`Network::to_setting`]).
///
/// - `Public`: the relays and the address service Number 0 (the makers of iroh) runs for everyone. Works between cities, no setup.
///   Those servers see that two addresses talked and when, never a drawing, a code's secret words, or a comment.
/// - `Local`: nobody's servers. The two copies find each other on the same wifi or wire (mDNS). Perfect in a house or a studio.
/// - `Own`: a relay and an address service you run (the `iroh-relay` and `iroh-dns-server` programs), so nothing leaves your servers.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Network {
    #[default]
    Public,
    Local,
    Own { relay: String, discovery: String },
}

impl Network {
    /// The line the preferences keep.
    pub fn to_setting(&self) -> String {
        match self {
            Network::Public => "public".into(),
            Network::Local => "local".into(),
            Network::Own { relay, discovery } => format!("own {relay} {discovery}"),
        }
    }

    /// Reads that line back. Anything odd means the default, never a failure.
    pub fn from_setting(s: &str) -> Network {
        let mut it = s.split_whitespace();
        match it.next() {
            Some("local") => Network::Local,
            Some("own") => match (it.next(), it.next()) {
                (Some(r), Some(d)) if r.parse::<RelayUrl>().is_ok() && url::Url::parse(d).is_ok() => Network::Own { relay: r.into(), discovery: d.into() },
                _ => Network::Public,
            },
            _ => Network::Public,
        }
    }

    /// A short phrase for the screen.
    pub fn describe(&self) -> &'static str {
        match self {
            Network::Public => "the public relays",
            Network::Local => "this network only",
            Network::Own { .. } => "your own servers",
        }
    }
}

/// The key a code's meeting words make. The sender's endpoint is this key; the receiver dials its public half.
pub fn endpoint_key(meet: &[String]) -> SecretKey {
    let h: [u8; 32] = Sha256::digest(format!("frameling share v1 endpoint\n{}", meet.join("-")).as_bytes()).into();
    SecretKey::from_bytes(&h)
}

/// Options only tests and the `FRAMELING_SHARE_DIRECT` runs use: no servers at all, where each side is told by hand through an address
/// book. In one process it is shared memory; across processes it is a folder (`FRAMELING_SHARE_DIRECT=/some/folder`) where the sender
/// leaves its address under its key. Two copies on one machine can then talk over the loopback, whatever the network is.
#[derive(Clone, Default)]
pub struct Direct {
    book: Option<MemoryLookup>,
    dir: Option<std::path::PathBuf>,
}

impl Direct {
    /// An address book in this process.
    pub fn new() -> Direct {
        Direct { book: Some(MemoryLookup::new()), dir: None }
    }
    /// An address book in a folder, for two processes; None when the variable is not set.
    pub fn from_env() -> Direct {
        match std::env::var_os("FRAMELING_SHARE_DIRECT").map(std::path::PathBuf::from) {
            Some(dir) => {
                let _ = std::fs::create_dir_all(&dir);
                Direct { book: Some(MemoryLookup::new()), dir: Some(dir) }
            }
            None => Direct::default(),
        }
    }
    pub fn on(&self) -> bool {
        self.book.is_some()
    }
    /// Tells the address book where an endpoint is (the sender calls this once it is bound).
    pub fn announce(&self, ep: &Endpoint) {
        let Some(book) = &self.book else { return };
        book.add_endpoint_info(ep.addr());
        if let Some(dir) = &self.dir {
            if let Ok(text) = serde_json::to_string(&ep.addr()) {
                let _ = std::fs::write(dir.join(format!("{}.json", ep.id())), text);
            }
        }
    }
    /// Reads what a folder knows about an endpoint into this process's book.
    fn learn(&self, id: iroh::EndpointId) {
        let (Some(book), Some(dir)) = (&self.book, &self.dir) else { return };
        if let Ok(text) = std::fs::read_to_string(dir.join(format!("{id}.json"))) {
            if let Ok(addr) = serde_json::from_str::<EndpointAddr>(&text) {
                book.add_endpoint_info(addr);
            }
        }
    }
}

/// An endpoint on the chosen network. `key` is Some for the side that is dialed by a code.
pub async fn bind(network: &Network, key: Option<SecretKey>, alpns: &[&[u8]], direct: &Direct) -> Result<Endpoint> {
    let alpns: Vec<Vec<u8>> = alpns.iter().map(|a| a.to_vec()).collect();
    let mut b = match (direct.on(), network) {
        (true, _) => Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled).address_lookup(direct.book.clone().unwrap()),
        (false, Network::Public) => Endpoint::builder(presets::N0),
        (false, Network::Local) => Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled),
        (false, Network::Own { relay, discovery }) => {
            let relay: RelayUrl = relay.parse().context("the relay address")?;
            let pk = url::Url::parse(discovery).context("the discovery address")?;
            Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Custom(RelayMap::from(relay)))
                .address_lookup(PkarrPublisher::builder(pk.clone()))
                .address_lookup(PkarrResolver::builder(pk))
        }
    };
    if let Some(k) = key {
        b = b.secret_key(k);
    }
    let ep = b.alpns(alpns).bind().await.map_err(|e| anyhow!("{e}"))?;
    if !direct.on() && matches!(network, Network::Local) {
        let mdns = iroh_mdns_address_lookup::MdnsAddressLookup::builder().build(ep.id()).map_err(|e| anyhow!("{e}"))?;
        ep.address_lookup().map_err(|e| anyhow!("{e}"))?.add(mdns);
    }
    Ok(ep)
}

/// Waits until the endpoint can be reached (it has a home relay, or on `Local` and direct runs, an address), but never longer than
/// `ms`. False when it could not.
pub async fn online(ep: &Endpoint, network: &Network, direct: &Direct, ms: u64) -> bool {
    if direct.on() || matches!(network, Network::Local) {
        return true;
    }
    tokio::time::timeout(std::time::Duration::from_millis(ms), ep.online()).await.is_ok()
}

/// Delegates a stream and keeps its connection alive for as long as it is used.
struct Keep<T> {
    inner: T,
    _conn: Connection,
}

impl AsyncRead for Keep<RecvStream> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Cx<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for Keep<SendStream> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Cx<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        AsyncWrite::poll_write(Pin::new(&mut self.inner), cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Cx<'_>) -> Poll<std::io::Result<()>> {
        AsyncWrite::poll_flush(Pin::new(&mut self.inner), cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Cx<'_>) -> Poll<std::io::Result<()>> {
        AsyncWrite::poll_shutdown(Pin::new(&mut self.inner), cx)
    }
}

fn channel_of(conn: Connection, tx: SendStream, rx: RecvStream) -> Result<Channel> {
    // What both ends of THIS connection agree on and nobody else can know: the handshake is bound to it.
    let mut raw = [0u8; 32];
    conn.export_keying_material(&mut raw, b"frameling share v1", b"").map_err(|e| anyhow!("{e:?}"))?;
    Ok(Channel::new(Keep { inner: rx, _conn: conn.clone() }, Keep { inner: tx, _conn: conn }, raw.to_vec()))
}

/// Dials the sender a code points at, by its key alone: the address service finds the way.
pub async fn dial(ep: &Endpoint, meet: &[String], alpn: &[u8], direct: &Direct) -> Result<Channel> {
    let id = endpoint_key(meet).public();
    direct.learn(id);
    let addr = EndpointAddr::new(id);
    let conn = ep.connect(addr, alpn).await.map_err(|e| anyhow!("{e}"))?;
    let (tx, rx) = conn.open_bi().await.map_err(|e| anyhow!("{e}"))?;
    channel_of(conn, tx, rx)
}

/// The next person to arrive, as a channel ready for the handshake (the stream opens when they speak first).
pub async fn accept(ep: &Endpoint) -> Option<Channel> {
    loop {
        let incoming = ep.accept().await?;
        let Ok(connecting) = incoming.accept() else { continue };
        let Ok(conn) = connecting.await else { continue };
        let Ok((tx, rx)) = conn.accept_bi().await else { continue };
        if let Ok(ch) = channel_of(conn, tx, rx) {
            return Some(ch);
        }
    }
}
