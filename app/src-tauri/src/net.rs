//! Réseau local : un seul petit socket UDP, aucun minuteur.
//! Au repos, le fil de réception dort dans `recv_from` : zéro calcul.

use serde::{Deserialize, Serialize};
use socket2::{Domain, Protocol, Socket, Type};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};

/// Port UDP commun à tous les potes.
pub const PORT: u16 = 47474;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Msg {
    /// « Je suis là » (au démarrage, ou après un changement de pseudo).
    Hello { id: String, name: String },
    /// Réponse directe à un Hello.
    HelloBack { id: String, name: String },
    /// Le Bat Signal, envoyé à tout le réseau.
    Signal { id: String, name: String, sig: String },
    /// Accusé de réception, envoyé à l'expéditeur seul.
    Received { id: String, name: String, sig: String },
    /// Réponse (accepté / refusé), envoyée à l'expéditeur seul.
    Answer { id: String, name: String, sig: String, accept: bool },
    /// « X a rejoint l'escouade », envoyé à tout le réseau.
    Joined { id: String, name: String, sig: String },
}

impl Msg {
    pub fn sender(&self) -> (&str, &str) {
        match self {
            Msg::Hello { id, name }
            | Msg::HelloBack { id, name }
            | Msg::Signal { id, name, .. }
            | Msg::Received { id, name, .. }
            | Msg::Answer { id, name, .. }
            | Msg::Joined { id, name, .. } => (id, name),
        }
    }
}

/// Préfixe pour ignorer tout paquet qui ne vient pas de l'app.
const MAGIC: &[u8] = b"BATSIG1";

/// Socket d'envoi : port libre choisi par le système. Les réponses directes
/// reviennent sur ce port-là, jamais sur le port commun : c'est plus fiable
/// (et ça permet de tester plusieurs « potes » sur une seule machine).
pub fn bind_sender() -> std::io::Result<UdpSocket> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    s.set_broadcast(true)?;
    Ok(s)
}

/// Socket d'écoute sur le port commun (reçoit les diffusions).
pub fn bind() -> std::io::Result<UdpSocket> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_reuse_address(true)?;
    #[cfg(unix)]
    s.set_reuse_port(true)?;
    s.set_broadcast(true)?;
    s.bind(&SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, PORT)).into())?;
    Ok(s.into())
}

pub fn encode(m: &Msg) -> Vec<u8> {
    let mut v = MAGIC.to_vec();
    v.extend(serde_json::to_vec(m).unwrap_or_default());
    v
}

pub fn decode(buf: &[u8]) -> Option<Msg> {
    buf.strip_prefix(MAGIC).and_then(|b| serde_json::from_slice(b).ok())
}

/// Adresses de diffusion : générale + celle de chaque réseau (Wi-Fi, Ethernet…).
fn broadcast_targets() -> Vec<SocketAddr> {
    let mut out = vec![SocketAddr::from((Ipv4Addr::BROADCAST, PORT))];
    if let Ok(ifs) = if_addrs::get_if_addrs() {
        for i in ifs {
            if i.is_loopback() {
                continue;
            }
            if let if_addrs::IfAddr::V4(v4) = i.addr {
                if let Some(b) = v4.broadcast {
                    let a = SocketAddr::from((b, PORT));
                    if !out.contains(&a) {
                        out.push(a);
                    }
                }
            }
        }
    }
    out
}

pub fn broadcast(sock: &UdpSocket, m: &Msg) {
    let data = encode(m);
    for t in broadcast_targets() {
        let _ = sock.send_to(&data, t);
    }
}

pub fn send_to(sock: &UdpSocket, to: SocketAddr, m: &Msg) {
    let _ = sock.send_to(&encode(m), to);
}
