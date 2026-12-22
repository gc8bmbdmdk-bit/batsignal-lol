//! Serveur relais en ligne (Supabase, offre gratuite).
//!
//! * Les actions (bonjour, lancer, répondre, quitter) sont de simples appels
//!   HTTPS aux fonctions SQL `bat_*` (voir `serveur/supabase.sql`).
//! * Les événements arrivent par UNE connexion WebSocket (Supabase Realtime) :
//!   au repos, le fil dort dans la lecture et ne se réveille que toutes les
//!   25 s pour le « battement de cœur » exigé par le serveur. Rien d'autre.

use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

/// Adresse et clé publique du projet Supabase.
#[derive(Clone, Debug)]
pub struct Serveur {
    pub url: String,
    pub cle: String,
}

/// Serveur intégré à l'app au moment de la compilation (voir build.rs et
/// `relais.json`), remplaçable par les variables BATSIGNAL_SUPABASE_URL et
/// BATSIGNAL_SUPABASE_KEY (tests).
pub fn serveur() -> Option<Serveur> {
    let url = std::env::var("BATSIGNAL_SUPABASE_URL")
        .ok()
        .or_else(|| option_env!("BATSIGNAL_SUPABASE_URL").map(String::from))?;
    let cle = std::env::var("BATSIGNAL_SUPABASE_KEY")
        .ok()
        .or_else(|| option_env!("BATSIGNAL_SUPABASE_KEY").map(String::from))?;
    let url = url.trim().trim_end_matches('/').to_string();
    let cle = cle.trim().to_string();
    if url.is_empty() || cle.is_empty() {
        return None;
    }
    Some(Serveur { url, cle })
}

/// « Les Potes 2026 » → « lespotes2026 » : majuscules, espaces et accents ignorés.
pub fn normaliser(code: &str) -> String {
    code.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

/// Empreinte du code d'escouade : le code en clair ne quitte jamais l'ordinateur.
pub fn empreinte(code: &str) -> String {
    let h = Sha256::digest(format!("batsignal:{}", normaliser(code)).as_bytes());
    h.iter().map(|b| format!("{b:02x}")).collect()
}

// ---------------------------------------------------------------- appels HTTPS

/// Choisit « ring » pour le chiffrement TLS (une seule fois).
fn tls() {
    static FAIT: std::sync::Once = std::sync::Once::new();
    #[allow(deprecated)] // ring : pas d'algorithmes post-quantiques, sans importance ici
    FAIT.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

fn agent() -> ureq::Agent {
    tls();
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .http_status_as_error(false)
        .build()
        .into()
}

impl Serveur {
    /// Appelle une fonction `bat_*` du serveur.
    pub fn rpc(&self, fonction: &str, corps: Value) -> Result<Value, String> {
        let mut rep = agent()
            .post(&format!("{}/rest/v1/rpc/{fonction}", self.url))
            .header("apikey", &self.cle)
            .header("Content-Type", "application/json")
            .send(corps.to_string())
            .map_err(|e| format!("serveur injoignable ({e})"))?;
        let status = rep.status().as_u16();
        let texte = rep.body_mut().read_to_string().unwrap_or_default();
        if !(200..300).contains(&status) {
            return Err(format!("erreur du serveur {status} : {texte}"));
        }
        if texte.trim().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&texte).map_err(|e| format!("réponse illisible ({e})"))
    }

    fn adresse_ws(&self) -> String {
        let base = if let Some(r) = self.url.strip_prefix("https://") {
            format!("wss://{r}")
        } else if let Some(r) = self.url.strip_prefix("http://") {
            format!("ws://{r}")
        } else {
            self.url.clone()
        };
        format!("{base}/realtime/v1/websocket?apikey={}&vsn=1.0.0", self.cle)
    }
}

/// Qui je suis, dans quelle escouade, sur quel serveur.
#[derive(Clone, Debug)]
pub struct Session {
    pub serveur: Serveur,
    pub escouade: String,
    pub id: String,
}

impl Session {
    pub fn appel(&self, fonction: &str, mut corps: Value) -> Result<Value, String> {
        if let Some(o) = corps.as_object_mut() {
            o.insert("p_escouade".into(), json!(self.escouade));
            o.insert("p_membre".into(), json!(self.id));
        }
        self.serveur.rpc(fonction, corps)
    }
}

// ---------------------------------------------------------------- événements

#[derive(Debug, Clone, Deserialize)]
pub struct Membre {
    pub id: String,
    pub pseudo: String,
}

#[derive(Debug, Clone)]
pub enum Evenement {
    /// Connexion établie (ou rétablie) : il faut dire bonjour et relire l'état.
    Connecte,
    /// Connexion perdue (l'app réessaie toute seule).
    Deconnecte,
    Membre(Membre),
    Depart { id: String },
    Signal { sig: String, de: String, pseudo: String, reste_s: u64 },
    Reponse { sig: String, pour: String, id: String, pseudo: String, etat: String },
    /// Potes connectés en ce moment (liste complète).
    Presents(Presence),
    /// Arrivées / départs depuis la liste précédente.
    PresenceDiff { arrivees: Presence, departs: Presence },
}

/// Potes connectés : id → connexions ouvertes. Après une coupure, l'ancienne
/// connexion d'un pote ne disparaît du serveur qu'après son retour : il faut
/// compter par connexion, sinon ce départ tardif l'affichait « hors ligne ».
#[derive(Debug, Clone, Default)]
pub struct Presence(BTreeMap<String, BTreeSet<String>>);

impl Presence {
    fn lire(v: &Value) -> Self {
        let refs = |m: &Value| m["metas"].as_array().into_iter().flatten().map(|x| s(x, "phx_ref")).collect();
        Presence(v.as_object().into_iter().flatten().map(|(id, m)| (id.clone(), refs(m))).collect())
    }
    pub fn appliquer(&mut self, arrivees: Presence, departs: Presence) {
        for (id, refs) in arrivees.0 {
            self.0.entry(id).or_default().extend(refs);
        }
        for (id, refs) in departs.0 {
            if let Some(ouvertes) = self.0.get_mut(&id) {
                ouvertes.retain(|r| !refs.contains(r));
                if ouvertes.is_empty() {
                    self.0.remove(&id);
                }
            }
        }
    }
    pub fn en_ligne(&self, id: &str) -> bool {
        self.0.contains_key(id)
    }
    pub fn nombre(&self) -> usize {
        self.0.len()
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

fn s(v: &Value, k: &str) -> String {
    match &v[k] {
        Value::String(x) => x.clone(),
        Value::Null => String::new(),
        x => x.to_string(),
    }
}

fn lire(texte: &str, topic: &str) -> Option<Evenement> {
    let m: Value = serde_json::from_str(texte).ok()?;
    if m["topic"].as_str() != Some(topic) {
        return None;
    }
    let p = &m["payload"];
    match m["event"].as_str()? {
        "broadcast" => {
            let d = &p["payload"];
            match p["event"].as_str()? {
                "membre" => Some(Evenement::Membre(Membre { id: s(d, "id"), pseudo: s(d, "pseudo") })),
                "depart" => Some(Evenement::Depart { id: s(d, "id") }),
                "signal" => Some(Evenement::Signal {
                    sig: s(d, "sig"),
                    de: s(d, "de"),
                    pseudo: s(d, "pseudo"),
                    reste_s: d["reste_s"].as_u64().unwrap_or(300),
                }),
                "reponse" => Some(Evenement::Reponse {
                    sig: s(d, "sig"),
                    pour: s(d, "pour"),
                    id: s(d, "id"),
                    pseudo: s(d, "pseudo"),
                    etat: s(d, "etat"),
                }),
                _ => None,
            }
        }
        "presence_state" => Some(Evenement::Presents(Presence::lire(p))),
        "presence_diff" => Some(Evenement::PresenceDiff { arrivees: Presence::lire(&p["joins"]), departs: Presence::lire(&p["leaves"]) }),
        _ => None,
    }
}

// ---------------------------------------------------------------- connexion

/// Lien vers le fil de connexion : permet de le couper (changement de code
/// d'escouade, passage en mode réseau local).
#[derive(Default)]
pub struct Lien {
    generation: Mutex<u64>,
    /// Réveille le fil s'il attend avant un nouvel essai.
    reveil: Condvar,
    flux: Mutex<Option<TcpStream>>,
}

impl Lien {
    /// Arrête le fil en cours (il s'arrête au plus tard à sa prochaine lecture).
    pub fn couper(&self) -> u64 {
        let g = {
            let mut g = self.generation.lock().unwrap();
            *g += 1;
            *g
        };
        self.reveil.notify_all();
        if let Some(t) = self.flux.lock().unwrap().take() {
            let _ = t.shutdown(std::net::Shutdown::Both);
        }
        g
    }
    fn actif(&self, g: u64) -> bool {
        *self.generation.lock().unwrap() == g
    }
    /// Dort `d`, sans aucun réveil entre-temps, sauf si le lien est coupé.
    fn attendre(&self, g: u64, d: Duration) {
        let verrou = self.generation.lock().unwrap();
        let _ = self.reveil.wait_timeout_while(verrou, d, |actuelle| *actuelle == g);
    }
}

const BATTEMENT: Duration = Duration::from_secs(25);
/// Délai maximal pour se connecter, et pour envoyer un message.
const DELAI_RESEAU: Duration = Duration::from_secs(10);

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

fn tcp(ws: &Ws) -> Option<&TcpStream> {
    match ws.get_ref() {
        MaybeTlsStream::Plain(t) => Some(t),
        MaybeTlsStream::Rustls(t) => Some(t.get_ref()),
        _ => None,
    }
}

fn envoyer(ws: &mut Ws, v: Value) -> Result<(), String> {
    ws.send(Message::text(v.to_string())).map_err(|e| e.to_string())
}

/// Lance le fil de connexion. Il tourne jusqu'à `lien.couper()`, et se
/// reconnecte tout seul (coupure Wi-Fi, mise en veille…).
pub fn demarrer<F>(lien: Arc<Lien>, session: Session, quand: F)
where
    F: Fn(Evenement) + Send + 'static,
{
    let g = lien.couper();
    std::thread::spawn(move || {
        let mut attente = 2u64;
        while lien.actif(g) {
            let debut = Instant::now();
            let r = une_connexion(&lien, g, &session, &quand);
            if !lien.actif(g) {
                break;
            }
            if let Err(e) = r {
                if cfg!(debug_assertions) {
                    eprintln!("[batsignal] relais : {e}");
                }
            }
            quand(Evenement::Deconnecte);
            // Connexion restée ouverte longtemps : on réessaie vite.
            if debut.elapsed() > Duration::from_secs(120) {
                attente = 2;
            }
            lien.attendre(g, Duration::from_secs(attente));
            attente = (attente * 2).min(60);
        }
    });
}

/// Ouvre la connexion avec des délais à chaque étape. Sans eux, un réseau coupé
/// pendant l'ouverture bloquait le fil pour toujours : l'app ne recevait plus rien.
fn ouvrir(adresse: &str) -> Result<Ws, String> {
    let uri: tungstenite::http::Uri = adresse.parse().map_err(|_| "adresse invalide".to_string())?;
    let hote = uri.host().ok_or("adresse invalide")?;
    let port = uri.port_u16().unwrap_or(if uri.scheme_str() == Some("ws") { 80 } else { 443 });
    let mut erreur = "nom introuvable".to_string();
    for a in (hote, port).to_socket_addrs().map_err(|e| e.to_string())? {
        match TcpStream::connect_timeout(&a, DELAI_RESEAU) {
            Ok(t) => {
                let _ = t.set_nodelay(true);
                t.set_read_timeout(Some(DELAI_RESEAU)).map_err(|e| e.to_string())?;
                t.set_write_timeout(Some(DELAI_RESEAU)).map_err(|e| e.to_string())?;
                return tungstenite::client_tls(adresse, t).map(|(ws, _)| ws).map_err(|e| e.to_string());
            }
            Err(e) => erreur = e.to_string(),
        }
    }
    Err(erreur)
}

fn une_connexion<F: Fn(Evenement)>(lien: &Lien, g: u64, session: &Session, quand: &F) -> Result<(), String> {
    tls();
    let mut ws = ouvrir(&session.serveur.adresse_ws()).map_err(|e| format!("connexion : {e}"))?;
    *lien.flux.lock().unwrap() = tcp(&ws).and_then(|t| t.try_clone().ok());
    if !lien.actif(g) {
        return Ok(());
    }
    let topic = format!("realtime:bat:{}", session.escouade);
    envoyer(
        &mut ws,
        json!({
            "topic": topic, "event": "phx_join", "ref": "1", "join_ref": "1",
            "payload": { "config": {
                "broadcast": { "ack": false, "self": false },
                "presence": { "enabled": true, "key": session.id },
                "private": false
            }}
        }),
    )?;

    let mut rejoint = false;
    let mut num = 1u64;
    let mut dernier_battement = Instant::now();
    let mut battement_en_attente: Option<String> = None;
    loop {
        if !lien.actif(g) {
            let _ = ws.close(None);
            return Ok(());
        }
        // Battement de cœur toutes les 25 s ; sans réponse au suivant, on se reconnecte.
        if dernier_battement.elapsed() >= BATTEMENT {
            if battement_en_attente.is_some() {
                return Err("le serveur ne répond plus".into());
            }
            num += 1;
            let r = num.to_string();
            envoyer(&mut ws, json!({ "topic": "phoenix", "event": "heartbeat", "payload": {}, "ref": r }))?;
            battement_en_attente = Some(r);
            dernier_battement = Instant::now();
        }
        if let Some(t) = tcp(&ws) {
            let reste = BATTEMENT.saturating_sub(dernier_battement.elapsed()).max(Duration::from_millis(50));
            let _ = t.set_read_timeout(Some(reste));
        }
        match ws.read() {
            Ok(Message::Text(t)) => {
                let m: Value = serde_json::from_str(t.as_str()).unwrap_or(Value::Null);
                if m["event"] == "phx_reply" {
                    let r = m["ref"].as_str().unwrap_or("");
                    if battement_en_attente.as_deref() == Some(r) {
                        battement_en_attente = None;
                    } else if r == "1" && !rejoint {
                        if m["payload"]["status"] != "ok" {
                            return Err(format!("canal refusé : {}", m["payload"]));
                        }
                        rejoint = true;
                        num += 1;
                        envoyer(
                            &mut ws,
                            json!({
                                "topic": topic, "event": "presence", "ref": num.to_string(), "join_ref": "1",
                                "payload": { "type": "presence", "event": "track", "payload": { "id": session.id } }
                            }),
                        )?;
                        quand(Evenement::Connecte);
                    }
                    continue;
                }
                if m["event"] == "phx_error" || m["event"] == "phx_close" {
                    return Err(format!("canal fermé par le serveur : {}", m["payload"]));
                }
                if let Some(ev) = lire(t.as_str(), &topic) {
                    quand(ev);
                }
            }
            Ok(Message::Close(_)) => return Err("fermé par le serveur".into()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_normalise() {
        assert_eq!(normaliser("  Les Potes 2026 !"), "lespotes2026");
        assert_eq!(empreinte("Les Potes"), empreinte("lespotes"));
        assert_eq!(empreinte("x").len(), 64);
    }

    #[test]
    fn lit_un_signal() {
        let t = r#"{"topic":"realtime:bat:ab","event":"broadcast","ref":null,"payload":{"type":"broadcast","event":"signal","meta":{"id":"1"},"payload":{"sig":"s1","de":"d","pseudo":"Lux","reste_s":300}}}"#;
        match lire(t, "realtime:bat:ab") {
            Some(Evenement::Signal { sig, pseudo, reste_s, .. }) => {
                assert_eq!((sig.as_str(), pseudo.as_str(), reste_s), ("s1", "Lux", 300))
            }
            e => panic!("{e:?}"),
        }
        assert!(lire(t, "realtime:bat:autre").is_none());
    }

    #[test]
    fn presence_apres_une_coupure() {
        let p = |r: &str| Presence::lire(&json!({ "lux": { "metas": [{ "phx_ref": r }] } }));
        let mut presents = p("a");
        // Lux revient (connexion b) avant que le serveur n'oublie l'ancienne (a).
        presents.appliquer(p("b"), Presence::default());
        presents.appliquer(Presence::default(), p("a"));
        assert!(presents.en_ligne("lux"));
        presents.appliquer(Presence::default(), p("b"));
        assert!(!presents.en_ligne("lux"));
    }

    #[test]
    fn connexion_muette_abandonnee() {
        // Un serveur qui accepte mais ne répond jamais ne doit pas bloquer le fil.
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let debut = Instant::now();
        assert!(ouvrir(&format!("ws://{}/", l.local_addr().unwrap())).is_err());
        assert!(debut.elapsed() < DELAI_RESEAU + Duration::from_secs(5));
    }

    /// Contre le vrai serveur (réseau nécessaire) : `cargo test -- --ignored`.
    /// Escouade au hasard, aucune écriture dans la base.
    #[test]
    #[ignore]
    fn vrai_serveur() {
        let serveur = serveur().expect("relais.json");
        assert!(serveur.rpc("bat_ping", json!({})).unwrap().to_string().contains("pong"));
        let session = Session { serveur, escouade: empreinte(&uuid::Uuid::new_v4().to_string()), id: uuid::Uuid::new_v4().to_string() };
        let (tx, rx) = std::sync::mpsc::channel();
        let lien = Arc::new(Lien::default());
        let moi = session.id.clone();
        demarrer(lien.clone(), session, move |e| drop(tx.send(e)));
        let limite = Duration::from_secs(20);
        assert!(matches!(rx.recv_timeout(limite).unwrap(), Evenement::Connecte));
        // Notre propre présence revient : le format lu est bien celui du serveur.
        let mut presents = Presence::default();
        while !presents.en_ligne(&moi) {
            match rx.recv_timeout(limite).expect("présence jamais reçue") {
                Evenement::Presents(p) => presents = p,
                Evenement::PresenceDiff { arrivees, departs } => presents.appliquer(arrivees, departs),
                e => panic!("{e:?}"),
            }
        }
        lien.couper();
    }

    #[test]
    fn couper_reveille_le_fil() {
        let lien = Arc::new(Lien::default());
        let g = lien.couper();
        let (l2, debut) = (lien.clone(), Instant::now());
        let t = std::thread::spawn(move || l2.attendre(g, Duration::from_secs(30)));
        std::thread::sleep(Duration::from_millis(100));
        lien.couper();
        t.join().unwrap();
        assert!(debut.elapsed() < Duration::from_secs(5));
    }
}

