// Pas de console noire sous Windows en version finale.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod net;
mod platform;
mod relais;

use net::Msg;
use rand::seq::IndexedRandom;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::net::{SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::image::Image;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, Rect, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};

/// Journal de debug (seulement dans la version de test).
macro_rules! dlog {
    ($($t:tt)*) => { if cfg!(debug_assertions) { eprintln!("[batsignal] {}", format!($($t)*)); } };
}

/// Journal sur le disque (`journal.txt`, à côté de config.json) : les étapes de
/// l'affichage d'un appel, pour comprendre un portail qui ne s'est pas montré.
/// Rien n'est envoyé nulle part. Remis à zéro au lancement au-delà de 100 Ko.
static JOURNAL: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

fn journal(ligne: &str) {
    use std::io::Write;
    dlog!("{ligne}");
    let Some(chemin) = JOURNAL.get() else { return };
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(chemin) {
        let _ = writeln!(f, "{t} {:02}:{:02}:{:02} UTC  {ligne}", t / 3600 % 24, t / 60 % 60, t % 60);
    }
}

const AUTOSTART_ARG: &str = "--autostart";
/// Lancement avec cet argument (raccourci « Bat Signal LoL - Panneau » du menu
/// Démarrer) : ouvre le panneau de l'icône sans lancer de signal.
const PANEL_ARG: &str = "--panneau";

/// Durée de l'anti-spam et du suivi des réponses : 5 minutes.
/// (Réglable pour les tests avec la variable BATSIGNAL_COOLDOWN_SECS.)
fn cooldown() -> Duration {
    let secs = std::env::var("BATSIGNAL_COOLDOWN_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(300);
    Duration::from_secs(secs)
}

/// Messages variés quand un pote accepte.
const JOIN_LINES: &[&str] = &[
    "{} a rejoint l'escouade",
    "{} a répondu à l'appel",
    "{} a franchi le portail",
    "{} débarque sur la Faille",
    "{} est dans la place",
    "{} arrive, tenez la lane",
    "{} enfile son armure Hextech",
    "{} est chaud, lancez la file",
];

// ---------------------------------------------------------------- état

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct Config {
    id: String,
    name: String,
    /// Potes déjà vus sur le réseau local : id → pseudo.
    peers: BTreeMap<String, String>,
    /// Code d'escouade (mode en ligne). Vide = mode réseau local.
    escouade: String,
    /// Dernier signal lancé en réseau local (secondes Unix) : l'anti-spam tient
    /// même si on quitte puis relance l'app. En ligne, c'est le serveur qui vérifie.
    dernier_signal: u64,
}

#[derive(Clone, Copy, PartialEq)]
enum Status {
    NoAnswer,
    Seen,
    Accepted,
    Refused,
}

struct Incoming {
    sig: String,
    from_name: String,
    /// Adresse de l'expéditeur en réseau local ; None = signal reçu par le serveur relais.
    retour: Option<SocketAddr>,
    /// Fin de validité de l'appel.
    fin: SystemTime,
}

struct Inner {
    cfg: Config,
    cfg_path: PathBuf,
    /// Heure murale, pas `Instant` : sur Mac, `Instant` s'arrête pendant la veille
    /// et les 5 minutes duraient alors bien plus longtemps.
    last_sent: Option<SystemTime>,
    sig: Option<String>,
    statuses: BTreeMap<String, Status>,
    incoming: Option<Incoming>,
    /// Appels d'autres potes arrivés pendant que `incoming` attend une réponse.
    file: VecDeque<Incoming>,
    seen: VecDeque<String>,
    toast_seq: u64,
    /// Dernier état donné à l'icône (évite de la redessiner pour rien).
    icone: Option<(bool, String)>,
    /// Mode en ligne : membres de l'escouade (id → pseudo), potes connectés en
    /// ce moment, et état de la connexion au serveur relais.
    membres: BTreeMap<String, String>,
    presents: relais::Presence,
    connecte: bool,
}

struct Shared {
    inner: Mutex<Inner>,
    /// Envoi + réponses directes (port libre).
    sock: UdpSocket,
    /// Écoute des diffusions sur le port commun.
    /// None si le port est pris : le mode en ligne marche quand même.
    listen: Option<UdpSocket>,
    /// Connexion au serveur relais (mode en ligne).
    lien: Arc<relais::Lien>,
}

fn shared(app: &AppHandle) -> tauri::State<'_, Shared> {
    app.state::<Shared>()
}

impl Inner {
    fn save(&self) {
        if let Some(dir) = self.cfg_path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(s) = serde_json::to_string_pretty(&self.cfg) {
            // Écriture en deux temps : une coupure ne laisse jamais un fichier à moitié écrit.
            let tmp = self.cfg_path.with_extension("tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, &self.cfg_path);
            }
        }
    }
    fn me(&self) -> (String, String) {
        (self.cfg.id.clone(), self.cfg.name.clone())
    }
    /// Session en ligne si un serveur est intégré à l'app et qu'un code
    /// d'escouade est saisi (BATSIGNAL_MODE=local force le réseau local).
    fn session(&self) -> Option<relais::Session> {
        if std::env::var("BATSIGNAL_MODE").map(|m| m == "local").unwrap_or(false) {
            return None;
        }
        if relais::normaliser(&self.cfg.escouade).len() < 4 {
            return None;
        }
        Some(relais::Session {
            serveur: relais::serveur()?,
            escouade: relais::empreinte(&self.cfg.escouade),
            id: self.cfg.id.clone(),
        })
    }
    fn en_ligne(&self) -> bool {
        self.session().is_some()
    }
    /// Les potes de l'escouade, selon le mode.
    fn peers(&self) -> &BTreeMap<String, String> {
        if self.en_ligne() {
            &self.membres
        } else {
            &self.cfg.peers
        }
    }
    fn remaining(&self) -> Option<Duration> {
        // Heure de lancement dans le futur (horloge remise à l'heure) : on ne bloque pas.
        let passe = self.last_sent?.elapsed().ok()?;
        cooldown().checked_sub(passe).filter(|d| !d.is_zero())
    }
    /// Vrai si le message a déjà été traité (un même signal arrive
    /// souvent plusieurs fois : plusieurs réseaux, renvois).
    fn already_seen(&mut self, key: String) -> bool {
        if self.seen.contains(&key) {
            return true;
        }
        self.seen.push_back(key);
        if self.seen.len() > 200 {
            self.seen.pop_front();
        }
        false
    }
}

fn fmt_duration(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 60 {
        let m = (s + 59) / 60;
        format!("{m} min")
    } else {
        format!("{s} s")
    }
}

// ---------------------------------------------------------------- envoi

fn patience(app: &AppHandle, rem: Duration) {
    show_toast(
        app,
        "Patience, invocateur",
        &format!("Tu pourras relancer le signal dans {}", fmt_duration(rem)),
        "info",
    );
}

fn send_signal(app: &AppHandle) {
    let s = shared(app);
    let mut g = s.inner.lock().unwrap();
    if let Some(rem) = g.remaining() {
        drop(g);
        patience(app, rem);
        return;
    }
    let (id, name) = g.me();

    // Mode en ligne : le serveur relais vérifie l'anti-spam et prévient tout le monde.
    if let Some(sess) = g.session() {
        // Bloque un 2e double-clic pendant l'appel au serveur.
        g.last_sent = Some(SystemTime::now());
        drop(g);
        let app = app.clone();
        std::thread::spawn(move || {
            let r = sess.appel("bat_lancer", json!({ "p_pseudo": name, "p_duree_s": cooldown().as_secs() }));
            match r {
                Ok(r) if r["ok"] == true => {
                    let reste = Duration::from_secs(r["reste_s"].as_u64().unwrap_or(300));
                    commencer_suivi(&app, texte(&r["sig"]), reste);
                    show_toast(&app, "Bat Signal", "Signal envoyé ! Clique ici pour suivre les réponses.", "sent");
                }
                Ok(r) => {
                    // Déjà lancé il y a moins de 5 min (depuis un autre ordinateur, ou avant un redémarrage).
                    let reste = Duration::from_secs(r["reste_s"].as_u64().unwrap_or(60).max(1));
                    shared(&app).inner.lock().unwrap().last_sent = depuis(reste);
                    refresh_tray(&app);
                    patience(&app, reste);
                }
                Err(e) => {
                    dlog!("bat_lancer : {e}");
                    shared(&app).inner.lock().unwrap().last_sent = None;
                    refresh_tray(&app);
                    show_toast(&app, "Serveur injoignable", "Le signal n'est pas parti. Vérifie ta connexion internet.", "info");
                }
            }
        });
        return;
    }
    g.cfg.dernier_signal = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    g.save();
    drop(g);

    let sig = uuid::Uuid::new_v4().to_string();
    commencer_suivi(app, sig.clone(), cooldown());
    let msg = Msg::Signal { id, name, sig };
    net::broadcast(&s.sock, &msg);
    show_toast(app, "Bat Signal", "Signal envoyé ! Clique ici pour suivre les réponses.", "sent");

    // Renvois (l'UDP peut perdre un paquet).
    let app = app.clone();
    std::thread::spawn(move || {
        for wait in [1, 2] {
            std::thread::sleep(Duration::from_secs(wait));
            net::broadcast(&shared(&app).sock, &msg);
        }
    });
}

/// Instant de lancement tel qu'il reste `reste` avant la fin des 5 minutes.
fn depuis(reste: Duration) -> Option<SystemTime> {
    let passe = cooldown().saturating_sub(reste);
    SystemTime::now().checked_sub(passe)
}

fn texte(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Null => String::new(),
        x => x.to_string(),
    }
}

/// Mon signal `sig` est parti : suivi des réponses pendant `reste`, mise à jour
/// de l'icône toutes les 10 s pendant ce temps seulement. Ensuite : plus rien ne tourne.
fn commencer_suivi(app: &AppHandle, sig: String, reste: Duration) {
    {
        let s = shared(app);
        let mut g = s.inner.lock().unwrap();
        if g.sig.as_deref() == Some(sig.as_str()) {
            return;
        }
        g.sig = Some(sig.clone());
        g.last_sent = depuis(reste);
        g.statuses = g.peers().keys().map(|k| (k.clone(), Status::NoAnswer)).collect();
    }
    refresh_tray(app);
    let app = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(10));
        let s = shared(&app);
        let mut g = s.inner.lock().unwrap();
        if g.sig.as_deref() != Some(sig.as_str()) {
            break;
        }
        if g.remaining().is_none() {
            g.sig = None;
            g.statuses.clear();
            drop(g);
            refresh_tray(&app);
            break;
        }
        drop(g);
        refresh_tray(&app);
    });
}

// ---------------------------------------------------------------- réception

fn handle(app: &AppHandle, msg: Msg, from: SocketAddr) {
    let s = shared(app);
    let mut g = s.inner.lock().unwrap();
    if g.en_ligne() {
        return; // mode en ligne : le réseau local est ignoré
    }
    let (pid, pname) = msg.sender();
    let (pid, pname) = (pid.to_string(), pname.trim().to_string());
    if pid == g.cfg.id || pid.is_empty() {
        return; // notre propre diffusion qui revient
    }
    let pname = if pname.is_empty() { "Un pote".to_string() } else { pname };
    if g.cfg.peers.get(&pid) != Some(&pname) {
        g.cfg.peers.insert(pid.clone(), pname.clone());
        g.save();
    }
    let (my_id, my_name) = g.me();

    match msg {
        Msg::Hello { .. } => {
            drop(g);
            net::send_to(&s.sock, from, &Msg::HelloBack { id: my_id, name: my_name });
        }
        Msg::HelloBack { .. } => {}
        Msg::Signal { sig, .. } => {
            // Même signal reçu deux fois (renvois UDP) : on ne le montre qu'une fois,
            // mais on confirme à nouveau, la 1re confirmation a pu se perdre.
            let affiche = g.incoming.as_ref().is_some_and(|i| i.sig == sig);
            drop(g);
            if recevoir_signal(app, sig.clone(), pname, Some(from), cooldown()) || affiche {
                net::send_to(&s.sock, from, &Msg::Received { id: my_id, name: my_name, sig });
            }
        }
        Msg::Received { sig, .. } => {
            drop(g);
            noter_reponse(app, &sig, &pid, "recu");
        }
        Msg::Answer { sig, accept, .. } => {
            drop(g);
            noter_reponse(app, &sig, &pid, if accept { "accepte" } else { "refuse" });
        }
        Msg::Joined { sig, .. } => {
            drop(g);
            pote_arrive(app, &sig, &pid, &pname);
        }
    }
}

/// Un signal arrive. Renvoie true s'il est nouveau et montré tout de suite.
/// Si un autre appel attend déjà une réponse, il passe dans la file.
fn recevoir_signal(app: &AppHandle, sig: String, from_name: String, retour: Option<SocketAddr>, reste: Duration) -> bool {
    let s = shared(app);
    let mut g = s.inner.lock().unwrap();
    if g.already_seen(format!("s:{sig}")) {
        return false;
    }
    let appel = Incoming { sig: sig.clone(), from_name: from_name.clone(), retour, fin: SystemTime::now() + reste };
    if g.incoming.is_some() {
        g.file.push_back(appel);
        return false;
    }
    g.incoming = Some(appel);
    drop(g);
    on_incoming(app, sig, from_name);
    true
}

/// L'appel en cours est réglé : s'il y en a un autre en file, il prend sa place
/// (dans le panneau, avec une notif ; pas de 2e portail d'affilée).
fn appel_suivant(app: &AppHandle) {
    let s = shared(app);
    let mut g = s.inner.lock().unwrap();
    if g.incoming.is_some() {
        return;
    }
    let maintenant = SystemTime::now();
    while let Some(a) = g.file.pop_front() {
        if a.fin <= maintenant {
            continue;
        }
        let (sig, nom) = (a.sig.clone(), a.from_name.clone());
        g.incoming = Some(a);
        drop(g);
        refresh_tray(app);
        surveiller_expiration(app, sig);
        show_toast(app, "Appel entrant", &format!("{nom} t'appelle aussi ! Clique ici pour répondre."), "sent");
        return;
    }
}

/// Réponse d'un pote (reçu / accepte / refuse) à MON signal.
fn noter_reponse(app: &AppHandle, sig: &str, pid: &str, etat: &str) {
    let s = shared(app);
    let mut g = s.inner.lock().unwrap();
    if g.sig.as_deref() != Some(sig) {
        return;
    }
    let st = g.statuses.entry(pid.to_string()).or_insert(Status::NoAnswer);
    match etat {
        "accepte" => *st = Status::Accepted,
        "refuse" => *st = Status::Refused,
        _ if *st == Status::NoAnswer => *st = Status::Seen,
        _ => {}
    }
    drop(g);
    refresh_tray(app);
}

/// « X a rejoint l'escouade » : notif chez tout le monde.
fn pote_arrive(app: &AppHandle, sig: &str, pid: &str, pname: &str) {
    {
        let s = shared(app);
        let mut g = s.inner.lock().unwrap();
        if g.already_seen(format!("j:{sig}:{pid}")) {
            return;
        }
    }
    noter_reponse(app, sig, pid, "accepte");
    let line = JOIN_LINES.choose(&mut rand::rng()).unwrap_or(&JOIN_LINES[0]);
    show_toast(app, "Escouade", &line.replace("{}", pname), "joined");
}

fn on_incoming(app: &AppHandle, sig: String, from_name: String) {
    let fs = platform::is_fullscreen(app);
    journal(&format!("appel reçu (plein écran : {fs})"));
    if fs {
        // Déjà en plein écran (jeu, film) : juste un petit son.
        // La réponse reste possible depuis l'icône.
        platform::play_soft_sound();
    } else {
        open_overlay(app, &from_name);
    }
    refresh_tray(app);

    surveiller_expiration(app, sig);
}

/// Sans réponse au bout de 5 minutes, l'appel expire.
fn surveiller_expiration(app: &AppHandle, sig: String) {
    let app = app.clone();
    std::thread::spawn(move || loop {
        let s = shared(&app);
        let mut g = s.inner.lock().unwrap();
        let Some(inc) = g.incoming.as_ref().filter(|i| i.sig == sig) else { return };
        if let Ok(reste) = inc.fin.duration_since(SystemTime::now()) {
            drop(g);
            // Par tranches : un long sommeil ne compte pas le temps de veille du Mac,
            // et un appel périmé restait affiché au réveil.
            std::thread::sleep(reste.min(Duration::from_secs(15)) + Duration::from_millis(20));
            continue;
        }
        g.incoming = None;
        drop(g);
        // Le portail joue sa séquence « timeout » au prochain repos, puis se ferme seul.
        for w in portails(&app) {
            let _ = w.eval("window.batTimeout && batTimeout()");
        }
        fermer_portail_plus_tard(&app);
        refresh_tray(&app);
        appel_suivant(&app);
        return;
    });
}

/// Fenêtres du portail ouvertes. (Un nom différent à chaque ouverture : la fermeture
/// de l'ancienne n'est pas immédiate, et réutiliser son nom faisait échouer la suivante.)
fn portails(app: &AppHandle) -> Vec<WebviewWindow> {
    app.webview_windows().into_iter().filter(|(k, _)| k.starts_with("overlay")).map(|(_, w)| w).collect()
}

/// Filet de sécurité : une fois l'appel réglé, le portail ne reste jamais bloqué
/// à l'écran, même si la page ou une vidéo plante.
fn fermer_portail_plus_tard(app: &AppHandle) {
    let ouverts = portails(app);
    if ouverts.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(45));
        for w in ouverts {
            let _ = w.destroy(); // sans effet si déjà fermée
        }
    });
}

fn answer(app: &AppHandle, accept: bool) {
    let s = shared(app);
    let mut g = s.inner.lock().unwrap();
    let Some(inc) = g.incoming.take() else { return };
    let (id, name) = g.me();
    let sess = g.session();
    drop(g);
    match inc.retour {
        Some(addr) => {
            let reply = Msg::Answer { id: id.clone(), name: name.clone(), sig: inc.sig.clone(), accept };
            net::send_to(&s.sock, addr, &reply);
            net::send_to(&s.sock, addr, &reply);
            if accept {
                net::broadcast(&s.sock, &Msg::Joined { id, name, sig: inc.sig });
            }
        }
        None => {
            if let Some(sess) = sess {
                let etat = if accept { "accepte" } else { "refuse" };
                let app = app.clone();
                std::thread::spawn(move || {
                    let corps = json!({ "p_pseudo": name, "p_sig": inc.sig, "p_etat": etat });
                    // Deux essais : la réponse compte (sinon l'expéditeur ne voit rien).
                    if let Err(e) = sess.appel("bat_repondre", corps.clone()).or_else(|_| {
                        std::thread::sleep(Duration::from_secs(2));
                        sess.appel("bat_repondre", corps)
                    }) {
                        dlog!("bat_repondre : {e}");
                        show_toast(&app, "Serveur injoignable", "Ta réponse n'a pas pu être envoyée.", "info");
                    }
                });
            }
        }
    }
    fermer_portail_plus_tard(app);
    refresh_tray(app);
    appel_suivant(app);
}

// ---------------------------------------------------------------- serveur relais (mode en ligne)

/// (Re)lance la connexion au serveur relais selon les réglages, ou la coupe en mode local.
fn relancer_relais(app: &AppHandle) {
    let s = shared(app);
    let mut g = s.inner.lock().unwrap();
    g.connecte = false;
    g.presents.clear();
    g.membres.clear();
    let sess = g.session();
    drop(g);
    match sess {
        Some(sess) => {
            dlog!("relais : connexion à {} (escouade {}…)", sess.serveur.url, &sess.escouade[..8]);
            let app = app.clone();
            relais::demarrer(s.lien.clone(), sess, move |ev| on_relais(&app, ev));
        }
        None => {
            s.lien.couper();
        }
    }
    refresh_tray(app);
}

/// Événements du serveur relais (appelé depuis le fil de connexion).
fn on_relais(app: &AppHandle, ev: relais::Evenement) {
    use relais::Evenement as E;
    let s = shared(app);
    let mut g = s.inner.lock().unwrap();
    let me = g.cfg.id.clone();
    match ev {
        E::Connecte => {
            g.connecte = true;
            let (sess, name) = (g.session(), g.cfg.name.clone());
            drop(g);
            dlog!("relais : connecté");
            let Some(sess) = sess else { return };
            match sess.appel("bat_bonjour", json!({ "p_pseudo": name })) {
                Ok(etat) => appliquer_etat(app, &etat),
                Err(e) => dlog!("bat_bonjour : {e}"),
            }
            refresh_tray(app);
        }
        E::Deconnecte => {
            g.connecte = false;
            g.presents.clear();
            dlog!("relais : déconnecté, nouvel essai bientôt");
        }
        E::Membre(m) => {
            if m.id != me {
                g.membres.insert(m.id, m.pseudo);
            }
        }
        E::Depart { id } => {
            g.membres.remove(&id);
            g.statuses.remove(&id);
        }
        E::Presents(p) => g.presents = p,
        E::PresenceDiff { arrivees, departs } => g.presents.appliquer(arrivees, departs),
        E::Signal { sig, de, pseudo, reste_s } => {
            if de == me {
                return;
            }
            g.membres.insert(de, pseudo.clone());
            let (sess, name) = (g.session(), g.cfg.name.clone());
            drop(g);
            if recevoir_signal(app, sig.clone(), pseudo, None, Duration::from_secs(reste_s.max(1))) {
                // Accusé de réception : l'expéditeur voit « a vu le signal ».
                if let Some(sess) = sess {
                    let _ = sess.appel("bat_repondre", json!({ "p_pseudo": name, "p_sig": sig, "p_etat": "recu" }));
                }
            }
        }
        E::Reponse { sig, pour, id, pseudo, etat } => {
            if id == me {
                return;
            }
            g.membres.insert(id.clone(), pseudo.clone());
            drop(g);
            if pour == me {
                noter_reponse(app, &sig, &id, &etat);
            }
            if etat == "accepte" {
                pote_arrive(app, &sig, &id, &pseudo);
            }
        }
    }
}

/// État renvoyé par bat_bonjour : liste commune, appel en attente, mon signal en cours.
fn appliquer_etat(app: &AppHandle, etat: &Value) {
    let membres: Vec<relais::Membre> = serde_json::from_value(etat["membres"].clone()).unwrap_or_default();
    {
        let s = shared(app);
        let mut g = s.inner.lock().unwrap();
        g.membres = membres.into_iter().map(|m| (m.id, m.pseudo)).collect();
    }
    let mon = &etat["mon_signal"];
    if mon.is_object() {
        let reste = Duration::from_secs(mon["reste_s"].as_u64().unwrap_or(0).max(1));
        commencer_suivi(app, texte(&mon["sig"]), reste);
        let sig = texte(&mon["sig"]);
        for r in mon["reponses"].as_array().into_iter().flatten() {
            noter_reponse(app, &sig, &texte(&r["id"]), &texte(&r["etat"]));
        }
    }
    let appel = &etat["appel"];
    if appel.is_object() {
        on_relais(
            app,
            relais::Evenement::Signal {
                sig: texte(&appel["sig"]),
                de: texte(&appel["de"]),
                pseudo: texte(&appel["pseudo"]),
                reste_s: appel["reste_s"].as_u64().unwrap_or(1),
            },
        );
    }
}

fn start_listeners(app: &AppHandle) {
    let s = shared(app);
    for sock in std::iter::once(&s.sock).chain(&s.listen) {
        start_listener(app.clone(), sock.try_clone().expect("socket"));
    }
}

fn start_listener(app: AppHandle, sock: UdpSocket) {
    std::thread::spawn(move || {
        let mut buf = [0u8; 2048];
        loop {
            match sock.recv_from(&mut buf) {
                Ok((n, from)) => {
                    if let Some(msg) = net::decode(&buf[..n]) {
                        handle(&app, msg, from);
                    }
                }
                Err(_) => std::thread::sleep(Duration::from_millis(200)),
            }
        }
    });
}

// ---------------------------------------------------------------- fenêtres

/// Écran où se trouve la souris (sinon l'écran principal), en coordonnées logiques.
fn target_screen(app: &AppHandle) -> Option<(f64, f64, f64, f64)> {
    let mon = app
        .cursor_position()
        .ok()
        .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten())?;
    let sf = mon.scale_factor();
    let p = mon.position();
    let z = mon.size();
    Some((p.x as f64 / sf, p.y as f64 / sf, z.width as f64 / sf, z.height as f64 / sf))
}

fn open_overlay(app: &AppHandle, from_name: &str) {
    for w in portails(app) {
        let _ = w.destroy();
    }
    let n = numero(app);
    let (x, y, w, h) = target_screen(app).unwrap_or((0.0, 0.0, 1440.0, 900.0));
    // Test seulement : BATSIGNAL_DEMO=<fichier> contenant « accepte 14 » ou « refuse 14 »
    // fait cliquer le bouton tout seul au bout de 14 s (pour filmer la démo sans toucher la souris).
    let demo = if cfg!(debug_assertions) {
        std::env::var("BATSIGNAL_DEMO").ok().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default()
    } else {
        String::new()
    };
    let data = serde_json::json!({ "from": from_name, "demo": demo.trim() });
    let built = WebviewWindowBuilder::new(app, format!("overlay{n}"), WebviewUrl::App("overlay.html".into()))
        .title("Bat Signal")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        .position(x, y)
        .inner_size(w, h)
        .focused(true)
        .initialization_script(format!("window.__BAT = {data};"))
        .build();
    match built {
        Ok(win) => {
            journal(&format!("portail {n} : fenêtre créée ({w:.0} × {h:.0} en {x:.0}, {y:.0})"));
            let _ = win.set_focus();
        }
        Err(e) => {
            // Le signal ne doit jamais passer inaperçu.
            journal(&format!("portail {n} : création impossible ({e})"));
            show_toast(app, "Appel entrant", &format!("{from_name} t'appelle ! Clique ici pour répondre."), "sent");
        }
    }
}

/// Numéro unique pour nommer une fenêtre.
fn numero(app: &AppHandle) -> u64 {
    let s = shared(app);
    let mut g = s.inner.lock().unwrap();
    g.toast_seq += 1;
    g.toast_seq
}

fn show_toast(app: &AppHandle, title: &str, text: &str, kind: &str) {
    dlog!("toast [{kind}] {title} : {text}");
    if kind == "joined" && platform::is_fullscreen(app) {
        // Même règle que pour le portail : en plein écran, juste un petit son.
        platform::play_soft_sound();
        return;
    }
    let n = numero(app);
    // Première place libre dans la pile (le nom de la fenêtre contient sa place).
    let prises: BTreeSet<u32> = app
        .webview_windows()
        .keys()
        .filter_map(|k| k.strip_prefix("toast")?.split_once('-')?.0.parse().ok())
        .collect();
    let place = (0..).find(|p| !prises.contains(p)).unwrap_or(0);
    let (sx, sy, sw, _) = app
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| {
            let sf = m.scale_factor();
            (m.position().x as f64 / sf, m.position().y as f64 / sf, m.size().width as f64 / sf, 0.0)
        })
        .unwrap_or((0.0, 0.0, 1440.0, 0.0));
    // 420 × 124 : le cadre fait 400 × 104, plus 10 px de marge pour l'ombre.
    let (tw, th) = (420.0, 124.0);
    let top = if cfg!(target_os = "macos") { 34.0 } else { 16.0 };
    let data = serde_json::json!({ "title": title, "text": text, "kind": kind });
    let _ = WebviewWindowBuilder::new(app, format!("toast{place}-{n}"), WebviewUrl::App("toast.html".into()))
        .title("Bat Signal")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        .focused(false)
        .position(sx + sw - tw - 2.0, sy + top + place as f64 * (th - 14.0))
        .inner_size(tw, th)
        .initialization_script(format!("window.__TOAST = {data};"))
        .build();
}

fn open_settings(app: &AppHandle, welcome: bool) {
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let data = serde_json::json!({ "welcome": welcome });
    if let Ok(w) = WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("settings.html".into()))
        .title("Bat Signal LoL")
        // Fenêtre sans bordure système : le cadre Hextech est dessiné par la page.
        .decorations(false)
        .transparent(true)
        .shadow(false)
        // Windows : texte d'aide plus long (où trouver l'icône et le panneau).
        .inner_size(470.0, if relais::serveur().is_some() { 600.0 } else { 500.0 } + if cfg!(target_os = "macos") { 0.0 } else { 56.0 })
        .resizable(false)
        .center()
        .focused(true)
        .initialization_script(format!("window.__SETTINGS = {data};"))
        .build()
    {
        let _ = w.set_focus();
    }
}

// ---------------------------------------------------------------- icône

fn tray_icon(ready: bool) -> Image<'static> {
    #[cfg(target_os = "macos")]
    let bytes: &'static [u8] = if ready {
        include_bytes!("../icons/tray-ready-template.png")
    } else {
        include_bytes!("../icons/tray-wait-template.png")
    };
    #[cfg(not(target_os = "macos"))]
    let bytes: &'static [u8] = if ready {
        include_bytes!("../icons/tray-ready.png")
    } else {
        include_bytes!("../icons/tray-wait.png")
    };
    Image::from_bytes(bytes).expect("icône")
}

/// État de l'icône : prête ou non, et infobulle.
fn tray_state(app: &AppHandle) -> (bool, String) {
    let s = shared(app);
    let g = s.inner.lock().unwrap();
    let rem = g.remaining();
    let tip = match rem {
        None => "Bat Signal prêt".to_string(),
        Some(d) => format!("Signal lancé · relance possible dans {}", fmt_duration(d)),
    };
    (rem.is_none(), tip)
}

// ---------------------------------------------------------------- panneau de l'icône

/// Ce que la page du panneau affiche (remplace l'ancien menu natif, impossible à styler).
#[derive(Serialize)]
struct PanelPeer {
    name: String,
    /// accepted | refused | seen | none | idle
    status: &'static str,
    /// Mode en ligne : connecté en ce moment ? (None en réseau local)
    online: Option<bool>,
}

#[derive(Serialize)]
struct PanelView {
    name: String,
    ready: bool,
    remaining: u64,
    total: u64,
    incoming: Option<String>,
    peers: Vec<PanelPeer>,
    autostart: bool,
    /// local | en_ligne | injoignable
    mode: &'static str,
}

const PANEL_W: f64 = 360.0;
/// Dernière fermeture du panneau par perte de focus (pour ne pas le rouvrir
/// aussitôt quand le clic qui l'a fermé tombe sur l'icône).
static PANEL_CLOSED_AT: Mutex<Option<Instant>> = Mutex::new(None);
/// Ancrage du panneau : (x, bord de l'icône en y, ouvert vers le haut ?).
static PANEL_SHOWN_AT: Mutex<Option<Instant>> = Mutex::new(None);
static PANEL_ANCHOR: Mutex<(f64, f64, bool)> = Mutex::new((0.0, 0.0, false));

fn panel_view(app: &AppHandle) -> PanelView {
    let autostart = app.autolaunch().is_enabled().unwrap_or(false);
    let s = shared(app);
    let g = s.inner.lock().unwrap();
    let rem = g.remaining();
    let en_ligne = g.en_ligne();
    let online = |id: &String| en_ligne.then(|| g.connecte && g.presents.en_ligne(id));
    let mut peers: Vec<PanelPeer> = if g.sig.is_some() {
        g.statuses
            .iter()
            .map(|(id, st)| PanelPeer {
                name: g.peers().get(id).cloned().unwrap_or_else(|| "?".into()),
                status: match st {
                    Status::Accepted => "accepted",
                    Status::Refused => "refused",
                    Status::Seen => "seen",
                    Status::NoAnswer => "none",
                },
                online: online(id),
            })
            .collect()
    } else {
        g.peers().iter().map(|(id, n)| PanelPeer { name: n.clone(), status: "idle", online: online(id) }).collect()
    };
    peers.sort_by_key(|p| p.name.to_lowercase());
    PanelView {
        name: g.cfg.name.clone(),
        ready: rem.is_none(),
        remaining: rem.map(|d| d.as_secs() + 1).unwrap_or(0),
        total: cooldown().as_secs().max(1),
        incoming: g.incoming.as_ref().map(|i| i.from_name.clone()),
        peers,
        autostart,
        mode: match (en_ligne, g.connecte) {
            (false, _) => "local",
            (true, true) => "en_ligne",
            (true, false) => "injoignable",
        },
    }
}

fn close_panel(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("panel") {
        let _ = w.destroy();
    }
}

/// Ouvre (ou ferme) le panneau près de l'icône. `rect` = position de l'icône
/// dans la barre ; `click` = position du curseur (secours si `rect` est vide).
fn toggle_panel(app: &AppHandle, rect: &Rect, click: tauri::PhysicalPosition<f64>) {
    if app.get_webview_window("panel").is_some() {
        close_panel(app);
        return;
    }
    if PANEL_CLOSED_AT.lock().unwrap().map_or(false, |t| t.elapsed() < Duration::from_millis(350)) {
        return;
    }
    let monitors = app.available_monitors().unwrap_or_default();
    let mon = monitors
        .iter()
        .find(|m| {
            let (p, z) = (m.position(), m.size());
            click.x >= p.x as f64
                && click.x < p.x as f64 + z.width as f64
                && click.y >= p.y as f64
                && click.y < p.y as f64 + z.height as f64
        })
        .cloned()
        .or_else(|| app.primary_monitor().ok().flatten());
    let Some(mon) = mon else {
        open_panel_free(app);
        return;
    };
    let sf = mon.scale_factor();
    let (mp, mz) = (mon.position(), mon.size());
    let (mx, my, mw, mh) = (mp.x as f64 / sf, mp.y as f64 / sf, mz.width as f64 / sf, mz.height as f64 / sf);

    let rp = rect.position.to_physical::<f64>(sf);
    let rs = rect.size.to_physical::<f64>(sf);
    let (cx, top, bottom) = if rs.width > 0.0 && rs.height > 0.0 {
        ((rp.x + rs.width / 2.0) / sf, rp.y / sf, (rp.y + rs.height) / sf)
    } else {
        (click.x / sf, click.y / sf, click.y / sf)
    };
    // Coordonnées hors de l'écran (vu sur certains Windows quand l'icône est
    // dans la flèche ^) : on se rabat sur le coin de l'écran.
    if !(cx >= mx && cx <= mx + mw && top >= my - 1.0 && bottom <= my + mh + 1.0) {
        open_panel_free(app);
        return;
    }
    let above = opens_upward(top, my, mh);
    let x = (cx - PANEL_W / 2.0).clamp(mx + 4.0, (mx + mw - PANEL_W - 4.0).max(mx + 4.0));
    let edge = if above { top - 4.0 } else { bottom + 4.0 };
    build_panel(app, x, edge, above);
}

/// Ouvre le panneau sans passer par l'icône (raccourci « Panneau », 2e lancement
/// pendant l'attente, clic sur une notification) : dans le coin de l'écran
/// principal près de l'horloge, au-dessus de la barre des tâches sous Windows,
/// sous la barre des menus sur Mac. S'il est déjà ouvert, on le ramène devant.
fn open_panel_free(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("panel") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        return;
    }
    let (x, edge, above) = app
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| {
            let sf = m.scale_factor();
            // Zone de travail = écran moins la barre des tâches / barre des menus.
            let wa = m.work_area();
            let (wx, wy) = (wa.position.x as f64 / sf, wa.position.y as f64 / sf);
            let (ww, wh) = (wa.size.width as f64 / sf, wa.size.height as f64 / sf);
            let x = (wx + ww - PANEL_W - 12.0).max(wx);
            if cfg!(target_os = "macos") {
                (x, wy + 6.0, false)
            } else {
                (x, wy + wh - 12.0, true)
            }
        })
        .unwrap_or((40.0, 40.0, false));
    build_panel(app, x, edge, above);
}

/// Crée la fenêtre du panneau, accrochée à `edge` (son bas si `above`, son haut sinon).
fn build_panel(app: &AppHandle, x: f64, edge: f64, above: bool) {
    *PANEL_ANCHOR.lock().unwrap() = (x, edge, above);
    // Hauteur provisoire, corrigée par la page (resize_panel).
    let h0 = 460.0;
    // Mac : fenêtre cachée jusqu'à ce que la page connaisse sa hauteur (pas de saut).
    // Windows : visible tout de suite. Une WebView2 dans une fenêtre cachée peut ne
    // jamais finir de charger la page, et le panneau ne s'affichait alors jamais.
    let visible_now = !cfg!(target_os = "macos");
    let built = WebviewWindowBuilder::new(app, "panel", WebviewUrl::App("panel.html".into()))
        .title("Bat Signal")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        .visible(visible_now)
        .focused(true)
        .position(x, panel_y(edge, above, h0))
        .inner_size(PANEL_W, h0)
        .build();
    let Ok(win) = built else {
        dlog!("panneau : création impossible");
        return;
    };
    *PANEL_SHOWN_AT.lock().unwrap() = Some(Instant::now());
    if visible_now {
        let _ = win.set_focus();
    }
    let app2 = app.clone();
    let w2 = win.clone();
    win.on_window_event(move |ev| {
        // Un clic ailleurs ferme le panneau, comme un menu.
        if let WindowEvent::Focused(false) = ev {
            // Windows envoie parfois une perte de focus juste à l'ouverture
            // (fermeture du menu de la flèche ^, focus qui passe à la WebView) :
            // on l'ignore les premiers instants, puis on revérifie un peu plus tard.
            if PANEL_SHOWN_AT.lock().unwrap().map_or(false, |t| t.elapsed() < Duration::from_millis(700)) {
                return;
            }
            *PANEL_CLOSED_AT.lock().unwrap() = Some(Instant::now());
            let (a3, w3) = (app2.clone(), w2.clone());
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(150));
                let _ = a3.run_on_main_thread(move || {
                    if !w3.is_focused().unwrap_or(false) {
                        let _ = w3.destroy();
                    }
                });
            });
        }
    });
    // Filet de sécurité : si la page n'a pas affiché le panneau, on l'affiche quand même.
    let a4 = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1200));
        let a5 = a4.clone();
        let _ = a4.run_on_main_thread(move || {
            if let Some(w) = a5.get_webview_window("panel") {
                if !w.is_visible().unwrap_or(true) {
                    dlog!("panneau : affiché par le filet de sécurité");
                    *PANEL_SHOWN_AT.lock().unwrap() = Some(Instant::now());
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            }
        });
    });
}

/// Ordonnée du haut du panneau, sans jamais dépasser du haut de l'écran.
fn panel_y(edge: f64, above: bool, h: f64) -> f64 {
    if above { (edge - h).max(0.0) } else { edge }
}

/// Lancer l'app alors qu'elle tourne déjà (double-clic sur le raccourci, Mac :
/// rouvrir l'app) : lance le signal, ou, si un signal est déjà en cours,
/// ouvre le panneau pour suivre les réponses (au lieu du simple « Patience »).
fn launch_again(app: &AppHandle) {
    let waiting = shared(app).inner.lock().unwrap().remaining().is_some();
    if waiting {
        open_panel_free(app);
    } else {
        send_signal(app);
    }
}

/// Barre en bas de l'écran (Windows) : le panneau s'ouvre vers le haut.
fn opens_upward(icon_top: f64, mon_y: f64, mon_h: f64) -> bool {
    icon_top > mon_y + mon_h / 2.0
}

fn refresh_tray(app: &AppHandle) {
    let Some(tray) = app.tray_by_id("main") else { return };
    let (ready, tip) = tray_state(app);
    let avant = shared(app).inner.lock().unwrap().icone.replace((ready, tip.clone()));
    if cfg!(debug_assertions) {
        let s = shared(app);
        let g = s.inner.lock().unwrap();
        let st: Vec<String> = g.statuses.iter().map(|(id, st)| format!("{}={}", g.peers().get(id).cloned().unwrap_or_default(), match st { Status::Accepted => "accepté", Status::Refused => "refusé", Status::Seen => "a vu", Status::NoAnswer => "rien" })).collect();
        dlog!("icône : {tip} | {} | en ligne : {}", st.join(", "), g.presents.nombre());
    }
    // Rien n'a changé à l'écran : on ne redessine pas l'icône.
    if avant.as_ref().map(|a| a.0) != Some(ready) {
        #[cfg(target_os = "macos")]
        let _ = tray.set_icon_templated(Some(tray_icon(ready)));
        #[cfg(not(target_os = "macos"))]
        let _ = tray.set_icon(Some(tray_icon(ready)));
    }
    if avant.as_ref().map(|a| &a.1) != Some(&tip) {
        let _ = tray.set_tooltip(Some(tip));
    }
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "send" => send_signal(app),
        "accept" | "refuse" => {
            answer(app, id == "accept");
            // Réponse depuis l'icône : le portail joue la fin choisie, puis se ferme seul.
            for w in portails(app) {
                let js = if id == "accept" { "batAnswer(true)" } else { "batAnswer(false)" };
                let _ = w.eval(&format!("window.batAnswer && {js}"));
            }
        }
        "settings" => open_settings(app, false),
        "autostart" => {
            let al = app.autolaunch();
            if al.is_enabled().unwrap_or(false) {
                let _ = al.disable();
            } else {
                let _ = al.enable();
            }
            refresh_tray(app);
        }
        "quit" => app.exit(0),
        _ => {}
    }
}

// ---------------------------------------------------------------- commandes (pages)
//
// Windows : créer une fenêtre depuis le fil principal (commande simple, clic sur
// l'icône, 2e lancement) bloque l'app pour de bon, c'est une limite connue de
// WebView2 (https://github.com/tauri-apps/wry/issues/583). Toute action qui peut
// ouvrir une fenêtre passe donc par un autre fil : `command(async)` ici,
// `hors_fil_principal` ailleurs.

fn hors_fil_principal(app: &AppHandle, f: impl FnOnce(&AppHandle) + Send + 'static) {
    let app = app.clone();
    std::thread::spawn(move || f(&app));
}

/// Clic sur une notification : elle se ferme et le panneau s'ouvre.
#[tauri::command(async)]
fn toast_clicked(app: AppHandle, window: WebviewWindow) {
    let _ = window.destroy();
    open_panel_free(&app);
}

#[tauri::command(async)]
fn answer_signal(app: AppHandle, accept: bool) {
    answer(&app, accept);
}

/// Étapes et erreurs du portail, notées par la page.
#[tauri::command]
fn portail_journal(window: WebviewWindow, texte: String) {
    let texte: String = texte.chars().filter(|c| !c.is_control()).take(200).collect();
    journal(&format!("{} : {texte}", window.label()));
}

#[tauri::command]
fn get_panel(app: AppHandle) -> PanelView {
    panel_view(&app)
}

/// Boutons du panneau : mêmes actions que l'ancien menu.
#[tauri::command(async)]
fn panel_action(app: AppHandle, id: String) {
    on_menu(&app, &id);
    if id != "autostart" {
        close_panel(&app);
    }
}

/// La page donne la hauteur de son contenu : on ajuste la fenêtre, on la place
/// contre l'icône et on l'affiche.
#[tauri::command]
fn resize_panel(app: AppHandle, height: f64) {
    let Some(w) = app.get_webview_window("panel") else { return };
    let (x, edge, above) = *PANEL_ANCHOR.lock().unwrap();
    // Jamais plus haut que l'écran.
    let max_h = w
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| m.size().height as f64 / m.scale_factor() - 40.0)
        .unwrap_or(900.0);
    let h = height.clamp(120.0, max_h);
    let _ = w.set_size(LogicalSize::new(PANEL_W, h));
    let _ = w.set_position(LogicalPosition::new(x, panel_y(edge, above, h)));
    if !w.is_visible().unwrap_or(false) {
        *PANEL_SHOWN_AT.lock().unwrap() = Some(Instant::now());
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[tauri::command]
fn close_window(window: WebviewWindow) {
    let _ = window.destroy();
}

#[derive(Serialize)]
struct SettingsView {
    name: String,
    peers: Vec<String>,
    port: u16,
    /// Code d'escouade saisi (vide = réseau local).
    escouade: String,
    /// Un serveur relais est intégré à cette version de l'app.
    serveur: bool,
    /// local | en_ligne | injoignable
    mode: &'static str,
}

#[tauri::command]
fn get_settings(app: AppHandle) -> SettingsView {
    let s = shared(&app);
    let g = s.inner.lock().unwrap();
    let mut peers: Vec<String> = g.peers().values().cloned().collect();
    peers.sort_by_key(|p| p.to_lowercase());
    let en_ligne = g.en_ligne();
    SettingsView {
        name: g.cfg.name.clone(),
        peers,
        port: net::PORT,
        escouade: g.cfg.escouade.clone(),
        serveur: relais::serveur().is_some(),
        mode: match (en_ligne, g.connecte) {
            (false, _) => "local",
            (true, true) => "en_ligne",
            (true, false) => "injoignable",
        },
    }
}

#[tauri::command(async)]
fn save_name(app: AppHandle, name: String) -> Result<(), String> {
    let name: String = name.trim().chars().take(24).collect();
    if name.is_empty() {
        return Err("Choisis un pseudo".into());
    }
    let s = shared(&app);
    let mut g = s.inner.lock().unwrap();
    g.cfg.name = name;
    g.save();
    let (id, name) = g.me();
    let sess = g.session();
    drop(g);
    match sess {
        // En ligne : le nouveau pseudo est envoyé à l'escouade.
        Some(sess) => {
            std::thread::spawn(move || {
                let _ = sess.appel("bat_bonjour", json!({ "p_pseudo": name }));
            });
        }
        None => net::broadcast(&s.sock, &Msg::Hello { id, name }),
    }
    refresh_tray(&app);
    Ok(())
}

/// Nouveau code d'escouade (vide = revenir au réseau local).
#[tauri::command(async)]
fn save_escouade(app: AppHandle, code: String) -> Result<(), String> {
    let code: String = code.trim().chars().take(40).collect();
    if !code.is_empty() && relais::normaliser(&code).len() < 4 {
        return Err("Le code doit faire au moins 4 lettres ou chiffres".into());
    }
    if !code.is_empty() && relais::serveur().is_none() {
        return Err("Cette version de l'app n'a pas de serveur en ligne".into());
    }
    let s = shared(&app);
    let mut g = s.inner.lock().unwrap();
    if relais::normaliser(&g.cfg.escouade) == relais::normaliser(&code) {
        g.cfg.escouade = code;
        g.save();
        return Ok(());
    }
    let ancienne = g.session();
    g.cfg.escouade = code;
    g.save();
    // Un signal en cours appartient à l'ancienne escouade.
    g.sig = None;
    g.statuses.clear();
    g.last_sent = None;
    // Les appels reçus aussi.
    g.incoming = None;
    g.file.clear();
    let local = !g.en_ligne();
    let (id, name) = g.me();
    drop(g);
    if let Some(old) = ancienne {
        std::thread::spawn(move || {
            let _ = old.appel("bat_quitter", json!({}));
        });
    }
    relancer_relais(&app);
    if local {
        net::broadcast(&s.sock, &Msg::Hello { id, name });
    }
    Ok(())
}

#[tauri::command]
fn forget_peers(app: AppHandle) {
    let s = shared(&app);
    let mut g = s.inner.lock().unwrap();
    if g.en_ligne() {
        return; // en ligne, la liste commune est gérée par le serveur
    }
    g.cfg.peers.clear();
    g.save();
    let (id, name) = g.me();
    drop(g);
    // On redemande qui est là.
    net::broadcast(&s.sock, &Msg::Hello { id, name });
}

// ---------------------------------------------------------------- démarrage

/// Faux si l'app tourne depuis le .dmg ou une copie temporaire de macOS.
fn emplacement_durable() -> bool {
    std::env::current_exe()
        .map(|p| {
            let p = p.to_string_lossy();
            !(cfg!(target_os = "macos") && (p.starts_with("/Volumes/") || p.contains("/AppTranslocation/")))
        })
        .unwrap_or(false)
}

fn default_name() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .map(|u| {
            let mut c = u.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .unwrap_or_else(|_| "Invocateur".into())
}

fn main() {
    let launched_quietly = std::env::args().any(|a| a == AUTOSTART_ARG);
    let launched_for_panel = std::env::args().any(|a| a == PANEL_ARG);

    tauri::Builder::default()
        // Doit être le premier plugin : un 2e lancement (double-clic sur
        // l'exe, raccourci du bureau) réveille l'app déjà ouverte.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if argv.iter().any(|a| a == PANEL_ARG) {
                hors_fil_principal(app, open_panel_free);
            } else if !argv.iter().any(|a| a == AUTOSTART_ARG) {
                hors_fil_principal(app, launch_again);
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![AUTOSTART_ARG]),
        ))
        .invoke_handler(tauri::generate_handler![
            answer_signal,
            portail_journal,
            close_window,
            toast_clicked,
            get_panel,
            panel_action,
            resize_panel,
            get_settings,
            save_name,
            save_escouade,
            forget_peers
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let handle = app.handle().clone();
            let cfg_path = app.path().app_config_dir()?.join("config.json");
            let first_run = !cfg_path.exists();
            let chemin_journal = cfg_path.with_file_name("journal.txt");
            if std::fs::metadata(&chemin_journal).is_ok_and(|m| m.len() > 100_000) {
                let _ = std::fs::remove_file(&chemin_journal);
            }
            let _ = JOURNAL.set(chemin_journal);
            let mut cfg: Config = std::fs::read_to_string(&cfg_path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            if cfg.id.is_empty() {
                cfg.id = uuid::Uuid::new_v4().to_string();
            }
            if cfg.name.trim().is_empty() {
                cfg.name = default_name();
            }
            // Test seulement : BATSIGNAL_ESCOUADE=<code> rejoint une escouade au lancement.
            if cfg!(debug_assertions) {
                if let Ok(c) = std::env::var("BATSIGNAL_ESCOUADE") {
                    cfg.escouade = c;
                }
            }
            let listen = net::bind().map_err(|e| dlog!("port UDP {} indisponible : {e}", net::PORT)).ok();
            let sock = net::bind_sender()?;
            let dernier = UNIX_EPOCH + Duration::from_secs(cfg.dernier_signal);
            let mut inner = Inner {
                cfg,
                cfg_path,
                last_sent: None,
                sig: None,
                statuses: BTreeMap::new(),
                incoming: None,
                file: VecDeque::new(),
                seen: VecDeque::new(),
                toast_seq: 0,
                icone: None,
                membres: BTreeMap::new(),
                presents: relais::Presence::default(),
                connecte: false,
            };
            if !inner.en_ligne() && inner.cfg.dernier_signal > 0 {
                inner.last_sent = Some(dernier);
            }
            inner.save();
            app.manage(Shared { inner: Mutex::new(inner), sock, listen, lien: Arc::new(relais::Lien::default()) });

            let (ready, tip) = tray_state(&handle);
            let tray = TrayIconBuilder::with_id("main");
            #[cfg(target_os = "macos")]
            let tray = tray.icon_templated(tray_icon(ready));
            #[cfg(not(target_os = "macos"))]
            let tray = tray.icon(tray_icon(ready));
            // Plus de menu natif : un clic sur l'icône ouvre le panneau Hextech.
            tray
                .tooltip(tip)
                .show_menu_on_left_click(false)
                .on_tray_icon_event(|tray, ev| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left | MouseButton::Right,
                        button_state: MouseButtonState::Up,
                        rect,
                        position,
                        ..
                    } = ev
                    {
                        hors_fil_principal(tray.app_handle(), move |app| toggle_panel(app, &rect, position));
                    }
                })
                .build(app)?;

            start_listeners(&handle);
            {
                let s = shared(&handle);
                let g = s.inner.lock().unwrap();
                let (id, name) = g.me();
                let en_ligne = g.en_ligne();
                drop(g);
                if en_ligne {
                    relancer_relais(&handle);
                } else {
                    net::broadcast(&s.sock, &Msg::Hello { id, name });
                }
            }

            // Test seulement : BATSIGNAL_OPEN_PANEL=1 ouvre le panneau de l'icône au lancement
            // (utile quand l'icône est introuvable, par exemple sur un serveur sans écran).
            if cfg!(debug_assertions) && std::env::var("BATSIGNAL_OPEN_PANEL").is_ok() {
                let h = handle.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(1500));
                    let rect = Rect {
                        position: tauri::PhysicalPosition::new(1380.0, 2.0).into(),
                        size: tauri::PhysicalSize::new(24.0, 22.0).into(),
                    };
                    toggle_panel(&h, &rect, tauri::PhysicalPosition::new(1392.0, 12.0));
                });
            }

            // Lancement au démarrage : activé au 1er lancement, puis réinscrit à chaque
            // fois s'il est actif, pour suivre l'app si elle a changé de dossier.
            // (pas en version de test, ni depuis le .dmg : emplacement temporaire)
            let al = handle.autolaunch();
            if !cfg!(debug_assertions) && emplacement_durable() && (first_run || al.is_enabled().unwrap_or(false)) {
                let _ = al.enable();
            }

            if first_run {
                refresh_tray(&handle);
                open_settings(&handle, true);
            } else if launched_for_panel {
                let h = handle.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(400));
                    open_panel_free(&h);
                });
            } else if !launched_quietly {
                // Lancer l'app = lancer le signal.
                let h = handle.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(400));
                    send_signal(&h);
                });
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("erreur au lancement de Bat Signal")
        .run(|app, event| match event {
            // Rester en arrière-plan quand on ferme une fenêtre.
            RunEvent::ExitRequested { api, code, .. } if code.is_none() => api.prevent_exit(),
            // Mac : rouvrir l'app (Finder, Spotlight, Launchpad) = lancer le signal.
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => hors_fil_principal(app, launch_again),
            _ => {
                let _ = app;
            }
        });
}
