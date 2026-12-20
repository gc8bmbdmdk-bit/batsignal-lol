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
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Wry};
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
            if let Some(w) = app.get_webview_window("overlay") {
                let _ = w.destroy();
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
    let data = serde_json::json!({ "from": from_name });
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
    let (tw, th) = (380.0, 104.0);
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
        .position(sx + sw - tw - 12.0, sy + top + open * (th + 6.0))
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
        .inner_size(440.0, 470.0)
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

fn build_menu(app: &AppHandle) -> tauri::Result<(Menu<Wry>, bool, String)> {
    let s = shared(app);
    let g = s.inner.lock().unwrap();
    let rem = g.remaining();
    let ready = rem.is_none();
    let mut items: Vec<Box<dyn IsMenuItem<Wry>>> = Vec::new();
    let label = |t: &str| MenuItem::with_id(app, "-", t, false, None::<&str>);
    let sep = || PredefinedMenuItem::separator(app);

    let tip = match rem {
        None => "Bat Signal prêt".to_string(),
        Some(d) => format!("Signal lancé · relance possible dans {}", fmt_duration(d)),
    };
    items.push(Box::new(label(&tip)?));
    items.push(Box::new(MenuItem::with_id(app, "send", "Lancer le signal", ready, None::<&str>)?));

    if let Some(inc) = &g.incoming {
        items.push(Box::new(sep()?));
        items.push(Box::new(label(&format!("{} t'appelle sur la Faille !", inc.from_name))?));
        items.push(Box::new(MenuItem::with_id(app, "accept", "Accepter", true, None::<&str>)?));
        items.push(Box::new(MenuItem::with_id(app, "refuse", "Refuser", true, None::<&str>)?));
    }

    if g.sig.is_some() {
        items.push(Box::new(sep()?));
        if g.statuses.is_empty() {
            items.push(Box::new(label("Aucun pote trouvé sur le réseau pour l'instant")?));
        } else {
            items.push(Box::new(label("Réponses de l'escouade :")?));
            let mut rows: Vec<(String, Status)> = g
                .statuses
                .iter()
                .map(|(id, st)| (g.cfg.peers.get(id).cloned().unwrap_or_else(|| "?".into()), *st))
                .collect();
            rows.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
            for (name, st) in rows {
                let txt = match st {
                    Status::Accepted => format!("✅ {name} : accepté"),
                    Status::Refused => format!("❌ {name} : refusé"),
                    Status::Seen => format!("👀 {name} : a vu le signal…"),
                    Status::NoAnswer => format!("💤 {name} : pas de réponse"),
                };
                items.push(Box::new(label(&txt)?));
            }
        }
    }

    items.push(Box::new(sep()?));
    items.push(Box::new(MenuItem::with_id(
        app,
        "settings",
        format!("Pseudo : {}…", g.cfg.name),
        true,
        None::<&str>,
    )?));
    drop(g);
    let auto = app.autolaunch().is_enabled().unwrap_or(false);
    items.push(Box::new(CheckMenuItem::with_id(
        app,
        "autostart",
        "Lancer au démarrage",
        true,
        auto,
        None::<&str>,
    )?));
    items.push(Box::new(MenuItem::with_id(app, "quit", "Quitter Bat Signal", true, None::<&str>)?));

    let refs: Vec<&dyn IsMenuItem<Wry>> = items.iter().map(|b| b.as_ref()).collect();
    Ok((Menu::with_items(app, &refs)?, ready, tip))
}

fn refresh_tray(app: &AppHandle) {
    let Some(tray) = app.tray_by_id("main") else { return };
    if let Ok((menu, ready, tip)) = build_menu(app) {
        if cfg!(debug_assertions) {
            let s = shared(app);
            let g = s.inner.lock().unwrap();
            let st: Vec<String> = g.statuses.iter().map(|(id, st)| format!("{}={}", g.cfg.peers.get(id).cloned().unwrap_or_default(), match st { Status::Accepted => "accepté", Status::Refused => "refusé", Status::Seen => "a vu", Status::NoAnswer => "rien" })).collect();
            dlog!("icône : {tip} | {}", st.join(", "));
        }
        let _ = tray.set_menu(Some(menu));
        #[cfg(target_os = "macos")]
        let _ = tray.set_icon_templated(Some(tray_icon(ready)));
        #[cfg(not(target_os = "macos"))]
        let _ = tray.set_icon(Some(tray_icon(ready)));
        let _ = tray.set_tooltip(Some(tip));
    }
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "send" => send_signal(app),
        "accept" | "refuse" => {
            answer(app, id == "accept");
            if let Some(w) = app.get_webview_window("overlay") {
                let _ = w.destroy();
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

            let (menu, ready, tip) = build_menu(&handle)?;
            let tray = TrayIconBuilder::with_id("main");
            #[cfg(target_os = "macos")]
            let tray = tray.icon_templated(tray_icon(ready));
            #[cfg(not(target_os = "macos"))]
            let tray = tray.icon(tray_icon(ready));
            tray
                .tooltip(tip)
                .menu(&menu)
                .show_menu_on_left_click(true)
                .on_menu_event(|app, ev| on_menu(app, ev.id.as_ref()))
                .build(app)?;

            start_listeners(&handle);
            {
                let s = shared(&handle);
                let (id, name) = s.inner.lock().unwrap().me();
                net::broadcast(&s.sock, &Msg::Hello { id, name });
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
