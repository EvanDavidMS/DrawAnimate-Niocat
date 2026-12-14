//! Preferencias que se recuerdan entre sesiones (tema, ventana, pincel…) en
//! `%APPDATA%\DrawAnimate-Niocat\ajustes.json`, y la asociación de los `.dan` con la app
//! (doble clic en un proyecto lo abre).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    pub dark: bool,
    pub width: f32,
    pub eraser: f32,
    pub stabilizer: f32,
    pub onion: bool,
    /// x, y, ancho, alto de la ventana (puntos)
    pub window: Option<[f32; 4]>,
    pub maximized: bool,
    /// ya se ofreció instalar (y dijo «Ahora no» o instaló)
    pub install_asked: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { dark: false, width: 6.0, eraser: 12.0, stabilizer: 0.0, onion: true, window: None, maximized: false, install_asked: false }
    }
}

fn path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("DrawAnimate-Niocat").join("ajustes.json"))
}

pub fn load() -> Settings {
    let Some(p) = path() else { return Settings::default() };
    let s: Settings = std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    Settings {
        width: s.width.clamp(1.0, 60.0),
        eraser: s.eraser.clamp(4.0, 80.0),
        stabilizer: s.stabilizer.clamp(0.0, 1.0),
        ..s
    }
}

pub fn save(s: &Settings) {
    let Some(p) = path() else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_vec_pretty(s) {
        let tmp = p.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

/// La ventana guardada, si todavía cabe en algún lado razonable.
pub fn window(s: &Settings) -> Option<([f32; 2], [f32; 2])> {
    let [x, y, w, h] = s.window?;
    if w < 600.0 || h < 400.0 || x < -200.0 || y < -50.0 || x > 8000.0 || y > 5000.0 {
        return None;
    }
    Some(([x, y], [w, h]))
}

/// Asocia los `.dan` a este .exe (solo para el usuario, sin permisos de administrador).
/// Se hace en segundo plano y solo si falta o apunta a otro .exe. Desde `target\` (desarrollo) no.
pub fn register_dan_files() {
    #[cfg(windows)]
    std::thread::spawn(|| {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        if crate::install::is_dev() {
            return;
        }
        // el instalado si existe (así los .dan no dependen de dónde quedó la descarga)
        let Some(exe) = crate::install::preferred_exe() else { return };
        let exe = exe.display().to_string();
        let cmd = format!("\"{exe}\" \"%1\"");
        let key = r"HKCU\Software\Classes\DrawAnimate.Proyecto";
        let reg = |args: &[&str]| {
            std::process::Command::new("reg").args(args).creation_flags(NO_WINDOW).output().ok()
        };
        let current = reg(&["query", &format!(r"{key}\shell\open\command"), "/ve"])
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        if current.contains(&cmd) {
            return;
        }
        reg(&["add", r"HKCU\Software\Classes\.dan", "/ve", "/d", "DrawAnimate.Proyecto", "/f"]);
        reg(&["add", key, "/ve", "/d", "Proyecto de DrawAnimate", "/f"]);
        reg(&["add", &format!(r"{key}\DefaultIcon"), "/ve", "/d", &format!("\"{exe}\",0"), "/f"]);
        reg(&["add", &format!(r"{key}\shell\open\command"), "/ve", "/d", &cmd, "/f"]);
        // avisar al Explorador para que muestre el icono nuevo
        notify_shell();
    });
}

#[cfg(windows)]
pub fn notify_shell() {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHChangeNotify(event: i32, flags: u32, a: *const std::ffi::c_void, b: *const std::ffi::c_void);
    }
    const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, 0, std::ptr::null(), std::ptr::null()) };
}
