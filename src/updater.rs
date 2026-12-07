//! Actualizador: al abrir revisa el último Release público de GitHub. Si hay una versión
//! más nueva, descarga el .exe, verifica su firma ed25519 (hecha con la llave privada
//! que solo existe en la PC de Evan y en los secretos de GitHub) y reemplaza el ejecutable.
//! La nueva versión se usa al reiniciar.
//!
//! Conexión: solo a api.github.com y github.com. Se puede apagar con la variable de
//! entorno DRAWANIMATE_NO_UPDATE=1.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::Deserialize;

pub const REPO: &str = "EvanDavidMS/DrawAnimate-Niocat";
pub const ASSET: &str = "DrawAnimate-Niocat.exe";
/// Llave pública (la privada NUNCA va en el repo). Generada con `cargo run --bin firmar -- --pub`.
const PUBKEY_B64: &str = "j+bcDWJpZWCXhUrt/y4roSyjIa8biXx0W90xxjGTE24=";

#[derive(Clone, PartialEq)]
pub enum State {
    Idle,
    Downloading(String),
    Ready(String),
    Failed,
}

pub type Shared = Arc<Mutex<State>>;

/// Ruta del .exe tomada al abrir, ANTES de reemplazarlo: en Windows `self_replace` renombra el
/// ejecutable en uso, y `current_exe()` después apunta al archivo viejo renombrado.
static EXE_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();

pub fn start(ctx: egui::Context) -> Shared {
    let state = Arc::new(Mutex::new(State::Idle));
    EXE_PATH.get_or_init(|| std::env::current_exe().ok());
    if cfg!(debug_assertions) || std::env::var_os("DRAWANIMATE_NO_UPDATE").is_some() {
        return state;
    }
    let s = state.clone();
    std::thread::spawn(move || {
        if run(&s, &ctx).is_err() {
            *s.lock().unwrap() = State::Failed;
        }
        ctx.request_repaint();
    });
    state
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

fn parse(v: &str) -> Option<(u64, u64, u64)> {
    let mut it = v.trim_start_matches('v').split('.').map(|x| x.split('-').next().unwrap_or("").parse::<u64>().ok());
    Some((it.next()??, it.next()??, it.next()??))
}

fn get(url: &str) -> Result<Vec<u8>, String> {
    let mut resp = ureq::get(url)
        .header("User-Agent", "DrawAnimate-Niocat-updater")
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?;
    resp.body_mut()
        .with_config()
        .limit(300 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| e.to_string())
}

fn verify(data: &[u8], sig_b64: &[u8]) -> Result<(), String> {
    let pk: [u8; 32] = STANDARD.decode(PUBKEY_B64).map_err(|e| e.to_string())?.try_into().map_err(|_| "llave")?;
    let vk = VerifyingKey::from_bytes(&pk).map_err(|e| e.to_string())?;
    let sig_txt = std::str::from_utf8(sig_b64).map_err(|e| e.to_string())?;
    let sig_bytes = STANDARD.decode(sig_txt.trim()).map_err(|e| e.to_string())?;
    let sig = Signature::from_slice(&sig_bytes).map_err(|e| e.to_string())?;
    vk.verify(data, &sig).map_err(|_| "firma inválida".to_owned())
}

fn run(state: &Shared, ctx: &egui::Context) -> Result<(), String> {
    let body = get(&format!("https://api.github.com/repos/{REPO}/releases/latest"))?;
    let rel: Release = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    let latest = parse(&rel.tag_name).ok_or("versión del release")?;
    let current = parse(env!("CARGO_PKG_VERSION")).ok_or("versión propia")?;
    if latest <= current {
        return Ok(());
    }
    let find = |name: &str| rel.assets.iter().find(|a| a.name == name).map(|a| a.browser_download_url.clone());
    let exe_url = find(ASSET).ok_or("falta el .exe")?;
    let sig_url = find(&format!("{ASSET}.sig")).ok_or("falta la firma")?;

    *state.lock().unwrap() = State::Downloading(rel.tag_name.clone());
    ctx.request_repaint();

    let exe = get(&exe_url)?;
    let sig = get(&sig_url)?;
    verify(&exe, &sig)?;

    let tmp = std::env::temp_dir().join(format!("DrawAnimate-Niocat-{}.exe", rel.tag_name));
    std::fs::write(&tmp, &exe).map_err(|e| e.to_string())?;
    let replaced = self_replace::self_replace(&tmp).map_err(|e| e.to_string());
    let _ = std::fs::remove_file(&tmp);
    replaced?;

    *state.lock().unwrap() = State::Ready(rel.tag_name);
    Ok(())
}

/// Abre la versión nueva (el .exe ya fue reemplazado).
pub fn restart() {
    let exe = EXE_PATH.get().cloned().flatten().or_else(|| std::env::current_exe().ok());
    if let Some(exe) = exe {
        let _ = std::process::Command::new(exe).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_order() {
        assert!(parse("v0.2.0") > parse("0.1.9"));
        assert!(parse("v1.0.0") > parse("v0.10.3"));
        assert_eq!(parse("v0.1.0"), Some((0, 1, 0)));
    }

    /// La llave privada local (si existe en esta PC) debe corresponder a PUBKEY_B64.
    #[test]
    fn local_key_matches_pubkey() {
        use ed25519_dalek::{Signer, SigningKey};
        let Ok(home) = std::env::var("USERPROFILE") else { return };
        let path = std::path::Path::new(&home).join(".drawanimate").join("firma-actualizaciones.key");
        let Ok(b64) = std::fs::read_to_string(path) else { return };
        let seed: [u8; 32] = STANDARD.decode(b64.trim()).unwrap().try_into().unwrap();
        let sk = SigningKey::from_bytes(&seed);
        let data = b"prueba DrawAnimate";
        let sig = STANDARD.encode(sk.sign(data).to_bytes());
        assert!(verify(data, sig.as_bytes()).is_ok());
        assert!(verify(b"otra cosa", sig.as_bytes()).is_err());
    }
}
