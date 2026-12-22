//! Ce qui dépend du système : détection du plein écran et petit son.

use tauri::AppHandle;

/// Vrai si l'utilisateur est en plein écran (jeu, film, présentation).
#[cfg(target_os = "macos")]
pub fn is_fullscreen(app: &AppHandle) -> bool {
    mode_plein_ecran(app) || fenetre_couvre_ecran()
}

/// Mode plein écran de macOS (bouton vert). Sur un MacBook à encoche, la fenêtre
/// s'arrête sous l'encoche et ne couvre donc pas tout l'écran : sa taille ne suffit
/// pas, on demande au système. À lire depuis le fil principal.
#[cfg(target_os = "macos")]
fn mode_plein_ecran(app: &AppHandle) -> bool {
    use objc2_app_kit::{NSApplication, NSApplicationPresentationOptions as Options};
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = app.run_on_main_thread(move || {
        let oui = objc2::MainThreadMarker::new().is_some_and(|mtm| {
            NSApplication::sharedApplication(mtm).currentSystemPresentationOptions().contains(Options::FullScreen)
        });
        let _ = tx.send(oui);
    });
    rx.recv_timeout(std::time::Duration::from_secs(1)).unwrap_or(false)
}

/// Fenêtre de devant exactement de la taille de l'écran (jeux « sans bordure »).
#[cfg(target_os = "macos")]
fn fenetre_couvre_ecran() -> bool {
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::number::CFNumber;
    use core_foundation::string::CFString;
    use core_graphics::display::CGDisplay;
    use core_graphics::window::{
        copy_window_info, kCGNullWindowID, kCGWindowListExcludeDesktopElements,
        kCGWindowListOptionOnScreenOnly,
    };

    let displays: Vec<_> = CGDisplay::active_displays()
        .unwrap_or_default()
        .into_iter()
        .map(|d| CGDisplay::new(d).bounds())
        .collect();
    let Some(list) = copy_window_info(
        kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements,
        kCGNullWindowID,
    ) else {
        return false;
    };
    let num = |d: &CFDictionary<CFString, CFType>, k: &'static str| -> Option<f64> {
        d.find(CFString::from_static_string(k))
            .and_then(|v| v.downcast::<CFNumber>())
            .and_then(|n| n.to_f64())
    };
    let me = std::process::id() as f64;
    // La liste est triée de l'avant vers l'arrière : on regarde la première
    // vraie fenêtre d'application (couche 0).
    for item in list.iter() {
        let dict: CFDictionary<CFString, CFType> =
            unsafe { CFDictionary::wrap_under_get_rule(*item as _) };
        if num(&dict, "kCGWindowLayer") != Some(0.0) {
            continue;
        }
        if num(&dict, "kCGWindowOwnerPID") == Some(me) {
            continue;
        }
        if num(&dict, "kCGWindowAlpha").unwrap_or(1.0) < 0.1 {
            continue;
        }
        let Some(b) = dict
            .find(CFString::from_static_string("kCGWindowBounds"))
            .and_then(|v| v.downcast::<CFDictionary>())
        else {
            continue;
        };
        let b: CFDictionary<CFString, CFType> =
            unsafe { CFDictionary::wrap_under_get_rule(b.as_concrete_TypeRef()) };
        let (x, y, w, h) = (
            num(&b, "X").unwrap_or(0.0),
            num(&b, "Y").unwrap_or(0.0),
            num(&b, "Width").unwrap_or(0.0),
            num(&b, "Height").unwrap_or(0.0),
        );
        if w < 200.0 || h < 200.0 {
            continue;
        }
        return displays.iter().any(|r| {
            (r.origin.x - x).abs() < 1.0
                && (r.origin.y - y).abs() < 1.0
                && (r.size.width - w).abs() < 1.0
                && (r.size.height - h).abs() < 1.0
        });
    }
    false
}

#[cfg(windows)]
pub fn is_fullscreen(_app: &AppHandle) -> bool {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::UI::Shell::{
        SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE,
        QUNS_RUNNING_D3D_FULL_SCREEN,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsZoomed,
        GWL_STYLE, WS_CAPTION,
    };

    unsafe {
        let hwnd = GetForegroundWindow();
        // Notre propre portail couvre tout l'écran : ce n'est pas un jeu.
        let mut pid = 0;
        if !hwnd.is_null() {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
        if pid == std::process::id() {
            return false;
        }
        // 1) Ce que Windows lui-même considère comme « ne pas déranger ».
        let mut state = 0;
        if SHQueryUserNotificationState(&mut state) == 0
            && (state == QUNS_BUSY
                || state == QUNS_RUNNING_D3D_FULL_SCREEN
                || state == QUNS_PRESENTATION_MODE)
        {
            return true;
        }
        // 2) Fenêtre au premier plan qui couvre tout son écran
        //    (LoL en « fenêtré sans bordure », vidéo plein écran…).
        if hwnd.is_null() {
            return false;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        let class = String::from_utf16_lossy(&class[..n.max(0) as usize]);
        if class == "Progman" || class == "WorkerW" || class == "Shell_TrayWnd" {
            return false; // bureau ou barre des tâches
        }
        // Fenêtre simplement agrandie (barre des tâches masquée) : elle garde sa barre
        // de titre, contrairement à un vrai plein écran.
        if IsZoomed(hwnd) != 0 && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION {
            return false;
        }
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut r) == 0 {
            return false;
        }
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(mon, &mut mi) == 0 {
            return false;
        }
        let m = mi.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn is_fullscreen(_app: &AppHandle) -> bool {
    false
}

/// Petit son discret (provisoire : le vrai son reste à choisir).
pub fn play_soft_sound() {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("afplay")
            .args(["-v", "0.6", "/System/Library/Sounds/Glass.aiff"])
            .spawn();
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC};
        let alias: Vec<u16> = "SystemNotification\0".encode_utf16().collect();
        PlaySoundW(alias.as_ptr(), std::ptr::null_mut(), SND_ALIAS | SND_ASYNC);
    }
}
