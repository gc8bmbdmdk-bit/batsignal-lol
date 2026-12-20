// Pas de console noire sous Windows en version finale.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod net;
mod platform;

use net::Msg;
use rand::seq::IndexedRandom;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::net::{SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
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

const AUTOSTART_ARG: &str = "--autostart";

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
struct Config {
    id: String,
    name: String,
    /// Potes déjà vus sur le réseau : id → pseudo.
    peers: BTreeMap<String, String>,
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
    addr: SocketAddr,
}

struct Inner {
    cfg: Config,
    cfg_path: PathBuf,
    last_sent: Option<Instant>,
    sig: Option<String>,
    statuses: BTreeMap<String, Status>,
    incoming: Option<Incoming>,
    seen: VecDeque<String>,
    toast_seq: u64,
}

struct Shared {
    inner: Mutex<Inner>,
    /// Envoi + réponses directes (port libre).
    sock: UdpSocket,
    /// Écoute des diffusions sur le port commun.
    listen: UdpSocket,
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
            let _ = std::fs::write(&self.cfg_path, s);
        }
    }
    fn me(&self) -> (String, String) {
        (self.cfg.id.clone(), self.cfg.name.clone())
    }
    fn remaining(&self) -> Option<Duration> {
        let t = self.last_sent?;
        cooldown().checked_sub(t.elapsed()).filter(|d| !d.is_zero())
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

fn send_signal(app: &AppHandle) {
    let s = shared(app);
    let mut g = s.inner.lock().unwrap();
    if let Some(rem) = g.remaining() {
        drop(g);
        show_toast(
            app,
            "Patience, invocateur",
            &format!("Tu pourras relancer le signal dans {}", fmt_duration(rem)),
            "info",
        );
        return;
    }
    let sig = uuid::Uuid::new_v4().to_string();
    g.sig = Some(sig.clone());
    g.last_sent = Some(Instant::now());
    g.statuses = g.cfg.peers.keys().map(|k| (k.clone(), Status::NoAnswer)).collect();
    let (id, name) = g.me();
    drop(g);

    let msg = Msg::Signal { id, name, sig: sig.clone() };
    net::broadcast(&s.sock, &msg);
    show_toast(app, "Bat Signal", "Signal envoyé !", "sent");
    refresh_tray(app);

    // Renvois (l'UDP peut perdre un paquet), puis mise à jour de l'icône
    // pendant les 5 minutes de suivi seulement. Ensuite : plus rien ne tourne.
    let app = app.clone();
    std::thread::spawn(move || {
        for wait in [1, 2] {
            std::thread::sleep(Duration::from_secs(wait));
            net::broadcast(&shared(&app).sock, &msg);
        }
        loop {
            std::thread::sleep(Duration::from_secs(10));
            let done = shared(&app).inner.lock().unwrap().remaining().is_none();
            if done {
                let s = shared(&app);
                let mut g = s.inner.lock().unwrap();
                if g.sig.as_deref() == Some(sig.as_str()) {
                    g.sig = None;
                    g.statuses.clear();
                }
                drop(g);
                refresh_tray(&app);
                break;
            }
            refresh_tray(&app);
        }
    });
}

// ---------------------------------------------------------------- réception

fn handle(app: &AppHandle, msg: Msg, from: SocketAddr) {
    let s = shared(app);
    let mut g = s.inner.lock().unwrap();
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
            if g.already_seen(format!("s:{sig}")) {
                return;
            }
            let busy = g.incoming.is_some();
            if !busy {
                g.incoming = Some(Incoming { sig: sig.clone(), from_name: pname.clone(), addr: from });
            }
            drop(g);
            net::send_to(&s.sock, from, &Msg::Received { id: my_id, name: my_name, sig: sig.clone() });
            if !busy {
                on_incoming(app, sig, pname);
            }
        }
        Msg::Received { sig, .. } => {
            if g.sig.as_deref() == Some(sig.as_str()) {
                let st = g.statuses.entry(pid).or_insert(Status::NoAnswer);
                if *st == Status::NoAnswer {
                    *st = Status::Seen;
                }
                drop(g);
                refresh_tray(app);
            }
        }
        Msg::Answer { sig, accept, .. } => {
            if g.sig.as_deref() == Some(sig.as_str()) {
                g.statuses.insert(pid, if accept { Status::Accepted } else { Status::Refused });
                drop(g);
                refresh_tray(app);
            }
        }
        Msg::Joined { sig, .. } => {
            if g.already_seen(format!("j:{sig}:{pid}")) {
                return;
            }
            let mine = g.sig.as_deref() == Some(sig.as_str());
            if mine {
                g.statuses.insert(pid, Status::Accepted);
            }
            drop(g);
            let line = JOIN_LINES.choose(&mut rand::rng()).unwrap_or(&JOIN_LINES[0]);
            show_toast(app, "Escouade", &line.replace("{}", &pname), "joined");
            if mine {
                refresh_tray(app);
            }
        }
    }
}

fn on_incoming(app: &AppHandle, sig: String, from_name: String) {
    let fs = platform::is_fullscreen();
    dlog!("signal reçu de {from_name} (plein écran : {fs})");
    if fs {
        // Déjà en plein écran (jeu, film) : juste un petit son.
        // La réponse reste possible depuis l'icône.
        platform::play_soft_sound();
    } else {
        open_overlay(app, &from_name);
    }
    refresh_tray(app);

    // Sans réponse au bout de 5 minutes, le signal expire.
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(cooldown());
        let s = shared(&app);
        let mut g = s.inner.lock().unwrap();
        if g.incoming.as_ref().map(|i| i.sig == sig).unwrap_or(false) {
            g.incoming = None;
            drop(g);
            // Le portail joue sa séquence « timeout » au prochain repos, puis se ferme seul.
            if let Some(w) = app.get_webview_window("overlay") {
                let _ = w.eval("window.batTimeout && batTimeout()");
            }
            refresh_tray(&app);
        }
    });
}

fn answer(app: &AppHandle, accept: bool) {
    let s = shared(app);
    let mut g = s.inner.lock().unwrap();
    let Some(inc) = g.incoming.take() else { return };
    let (id, name) = g.me();
    drop(g);
    let reply = Msg::Answer { id: id.clone(), name: name.clone(), sig: inc.sig.clone(), accept };
    net::send_to(&s.sock, inc.addr, &reply);
    net::send_to(&s.sock, inc.addr, &reply);
    if accept {
        net::broadcast(&s.sock, &Msg::Joined { id, name, sig: inc.sig });
    }
    refresh_tray(app);
}

fn start_listeners(app: &AppHandle) {
    let s = shared(app);
    for sock in [&s.sock, &s.listen] {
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
    dlog!("portail : signal de {from_name}");
    if let Some(w) = app.get_webview_window("overlay") {
        let _ = w.destroy();
    }
    let (x, y, w, h) = target_screen(app).unwrap_or((0.0, 0.0, 1440.0, 900.0));
    // Test seulement : BATSIGNAL_DEMO=<fichier> contenant « accepte 14 » ou « refuse 14 »
    // fait cliquer le bouton tout seul au bout de 14 s (pour filmer la démo sans toucher la souris).
    let demo = if cfg!(debug_assertions) {
        std::env::var("BATSIGNAL_DEMO").ok().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default()
    } else {
        String::new()
    };
    let data = serde_json::json!({ "from": from_name, "demo": demo.trim() });
    let built = WebviewWindowBuilder::new(app, "overlay", WebviewUrl::App("overlay.html".into()))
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
    if let Ok(win) = built {
        let _ = win.set_focus();
    }
}

fn show_toast(app: &AppHandle, title: &str, text: &str, kind: &str) {
    dlog!("toast [{kind}] {title} : {text}");
    let n = {
        let s = shared(app);
        let mut g = s.inner.lock().unwrap();
        g.toast_seq += 1;
        g.toast_seq
    };
    let open = app.webview_windows().keys().filter(|k| k.starts_with("toast")).count() as f64;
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
    let _ = WebviewWindowBuilder::new(app, format!("toast{n}"), WebviewUrl::App("toast.html".into()))
        .title("Bat Signal")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        .focused(false)
        .position(sx + sw - tw - 2.0, sy + top + open * (th - 14.0))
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
        .inner_size(470.0, 500.0)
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
}

const PANEL_W: f64 = 360.0;
/// Dernière fermeture du panneau par perte de focus (pour ne pas le rouvrir
/// aussitôt quand le clic qui l'a fermé tombe sur l'icône).
static PANEL_CLOSED_AT: Mutex<Option<Instant>> = Mutex::new(None);
/// Ancrage du panneau : (x, bord de l'icône en y, ouvert vers le haut ?).
static PANEL_ANCHOR: Mutex<(f64, f64, bool)> = Mutex::new((0.0, 0.0, false));

fn panel_view(app: &AppHandle) -> PanelView {
    let autostart = app.autolaunch().is_enabled().unwrap_or(false);
    let s = shared(app);
    let g = s.inner.lock().unwrap();
    let rem = g.remaining();
    let mut peers: Vec<PanelPeer> = if g.sig.is_some() {
        g.statuses
            .iter()
            .map(|(id, st)| PanelPeer {
                name: g.cfg.peers.get(id).cloned().unwrap_or_else(|| "?".into()),
                status: match st {
                    Status::Accepted => "accepted",
                    Status::Refused => "refused",
                    Status::Seen => "seen",
                    Status::NoAnswer => "none",
                },
            })
            .collect()
    } else {
        g.cfg.peers.values().map(|n| PanelPeer { name: n.clone(), status: "idle" }).collect()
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
    let Some(mon) = mon else { return };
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
    let above = opens_upward(top, my, mh);
    let x = (cx - PANEL_W / 2.0).clamp(mx + 4.0, (mx + mw - PANEL_W - 4.0).max(mx + 4.0));
    let edge = if above { top - 4.0 } else { bottom + 4.0 };
    *PANEL_ANCHOR.lock().unwrap() = (x, edge, above);

    let built = WebviewWindowBuilder::new(app, "panel", WebviewUrl::App("panel.html".into()))
        .title("Bat Signal")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        // Affichée par la page une fois sa hauteur connue (voir resize_panel).
        .visible(false)
        .focused(true)
        .position(x, if above { edge - 320.0 } else { edge })
        .inner_size(PANEL_W, 320.0)
        .build();
    if let Ok(win) = built {
        let app2 = app.clone();
        let w2 = win.clone();
        win.on_window_event(move |ev| {
            // Un clic ailleurs ferme le panneau, comme un menu.
            if let WindowEvent::Focused(false) = ev {
                *PANEL_CLOSED_AT.lock().unwrap() = Some(Instant::now());
                let w3 = w2.clone();
                let _ = app2.run_on_main_thread(move || {
                    let _ = w3.destroy();
                });
            }
        });
    }
}

/// Barre en bas de l'écran (Windows) : le panneau s'ouvre vers le haut.
fn opens_upward(icon_top: f64, mon_y: f64, mon_h: f64) -> bool {
    icon_top > mon_y + mon_h / 2.0
}

fn refresh_tray(app: &AppHandle) {
    let Some(tray) = app.tray_by_id("main") else { return };
    let (ready, tip) = tray_state(app);
    if cfg!(debug_assertions) {
        let s = shared(app);
        let g = s.inner.lock().unwrap();
        let st: Vec<String> = g.statuses.iter().map(|(id, st)| format!("{}={}", g.cfg.peers.get(id).cloned().unwrap_or_default(), match st { Status::Accepted => "accepté", Status::Refused => "refusé", Status::Seen => "a vu", Status::NoAnswer => "rien" })).collect();
        dlog!("icône : {tip} | {}", st.join(", "));
    }
    #[cfg(target_os = "macos")]
    let _ = tray.set_icon_templated(Some(tray_icon(ready)));
    #[cfg(not(target_os = "macos"))]
    let _ = tray.set_icon(Some(tray_icon(ready)));
    let _ = tray.set_tooltip(Some(tip));
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "send" => send_signal(app),
        "accept" | "refuse" => {
            answer(app, id == "accept");
            // Réponse depuis l'icône : le portail joue la fin choisie, puis se ferme seul.
            if let Some(w) = app.get_webview_window("overlay") {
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

#[tauri::command]
fn answer_signal(app: AppHandle, accept: bool) {
    answer(&app, accept);
}

#[tauri::command]
fn get_panel(app: AppHandle) -> PanelView {
    panel_view(&app)
}

/// Boutons du panneau : mêmes actions que l'ancien menu.
#[tauri::command]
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
    let _ = w.set_position(LogicalPosition::new(x, if above { edge - h } else { edge }));
    if !w.is_visible().unwrap_or(false) {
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
}

#[tauri::command]
fn get_settings(app: AppHandle) -> SettingsView {
    let s = shared(&app);
    let g = s.inner.lock().unwrap();
    let mut peers: Vec<String> = g.cfg.peers.values().cloned().collect();
    peers.sort_by_key(|p| p.to_lowercase());
    SettingsView { name: g.cfg.name.clone(), peers, port: net::PORT }
}

#[tauri::command]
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
    drop(g);
    net::broadcast(&s.sock, &Msg::Hello { id, name });
    refresh_tray(&app);
    Ok(())
}

#[tauri::command]
fn forget_peers(app: AppHandle) {
    let s = shared(&app);
    let mut g = s.inner.lock().unwrap();
    g.cfg.peers.clear();
    g.save();
    let (id, name) = g.me();
    drop(g);
    // On redemande qui est là.
    net::broadcast(&s.sock, &Msg::Hello { id, name });
}

// ---------------------------------------------------------------- démarrage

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

    tauri::Builder::default()
        // Doit être le premier plugin : un 2e lancement (double-clic sur
        // l'exe, raccourci du bureau) réveille l'app déjà ouverte.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if !argv.iter().any(|a| a == AUTOSTART_ARG) {
                send_signal(app);
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![AUTOSTART_ARG]),
        ))
        .invoke_handler(tauri::generate_handler![
            answer_signal,
            close_window,
            get_panel,
            panel_action,
            resize_panel,
            get_settings,
            save_name,
            forget_peers
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let handle = app.handle().clone();
            let cfg_path = app.path().app_config_dir()?.join("config.json");
            let first_run = !cfg_path.exists();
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
            let listen = net::bind().map_err(|e| format!("port UDP {} indisponible : {e}", net::PORT))?;
            let sock = net::bind_sender()?;
            let inner = Inner {
                cfg,
                cfg_path,
                last_sent: None,
                sig: None,
                statuses: BTreeMap::new(),
                incoming: None,
                seen: VecDeque::new(),
                toast_seq: 0,
            };
            inner.save();
            app.manage(Shared { inner: Mutex::new(inner), sock, listen });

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
                        toggle_panel(tray.app_handle(), &rect, position);
                    }
                })
                .build(app)?;

            start_listeners(&handle);
            {
                let s = shared(&handle);
                let (id, name) = s.inner.lock().unwrap().me();
                net::broadcast(&s.sock, &Msg::Hello { id, name });
            }

            // Test seulement : BATSIGNAL_OPEN_PANEL=1 ouvre le panneau de l'icône au lancement
            // (utile quand l'icône est introuvable, par exemple sur un serveur sans écran).
            if cfg!(debug_assertions) && std::env::var("BATSIGNAL_OPEN_PANEL").is_ok() {
                let h = handle.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(1500));
                    let hh = h.clone();
                    let _ = h.run_on_main_thread(move || {
                        let rect = Rect {
                            position: tauri::PhysicalPosition::new(1380.0, 2.0).into(),
                            size: tauri::PhysicalSize::new(24.0, 22.0).into(),
                        };
                        toggle_panel(&hh, &rect, tauri::PhysicalPosition::new(1392.0, 12.0));
                    });
                });
            }

            if first_run {
                // (pas en version de test, pour ne pas inscrire un exécutable temporaire)
                if !cfg!(debug_assertions) {
                    let _ = handle.autolaunch().enable();
                }
                refresh_tray(&handle);
                open_settings(&handle, true);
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
            RunEvent::Reopen { .. } => send_signal(app),
            _ => {
                let _ = app;
            }
        });
}
