//! «Instalar en esta PC»: copia el .exe a `%LOCALAPPDATA%\Programs\DrawAnimate-Niocat`, crea
//! accesos en el escritorio y en el menú Inicio (así aparece al buscarlo en Windows) y se
//! anota en «Aplicaciones instaladas» con su desinstalador (`--desinstalar`). Todo es solo para
//! el usuario: no pide permisos de administrador. Desde `target\` (desarrollo) no hace nada.

use std::path::PathBuf;

pub const NAME: &str = "DrawAnimate";
const DIR: &str = "DrawAnimate-Niocat";
const EXE: &str = "DrawAnimate-Niocat.exe";
const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\DrawAnimate-Niocat";

pub fn install_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Programs").join(DIR))
}

pub fn installed_exe() -> Option<PathBuf> {
    install_dir().map(|d| d.join(EXE))
}

fn same(a: &std::path::Path, b: &std::path::Path) -> bool {
    a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
}

pub fn is_dev() -> bool {
    std::env::current_exe().is_ok_and(|e| e.components().any(|c| c.as_os_str().eq_ignore_ascii_case("target")))
}

/// ¿Esta copia es la instalada?
pub fn running_installed() -> bool {
    match (std::env::current_exe(), installed_exe()) {
        (Ok(cur), Some(inst)) => same(&cur, &inst),
        _ => false,
    }
}

pub fn is_installed() -> bool {
    installed_exe().is_some_and(|p| p.exists())
}

/// El .exe al que deben apuntar los `.dan`: el instalado si existe, si no este.
pub fn preferred_exe() -> Option<PathBuf> {
    installed_exe().filter(|p| p.exists()).or_else(|| std::env::current_exe().ok())
}

#[cfg(windows)]
fn run(program: &str, args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new(program)
        .args(args)
        .creation_flags(NO_WINDOW)
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Comillas simples de PowerShell.
fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

#[cfg(windows)]
fn shortcuts(exe: &str, desktop: bool) -> bool {
    let mut script = String::from("$s = New-Object -ComObject WScript.Shell;");
    let mut dirs = vec!["([Environment]::GetFolderPath('Programs'))"];
    if desktop {
        dirs.push("([Environment]::GetFolderPath('Desktop'))");
    }
    for d in dirs {
        script += &format!(
            "$l = $s.CreateShortcut((Join-Path {d} '{NAME}.lnk')); $l.TargetPath = {exe}; \
             $l.WorkingDirectory = {dir}; $l.IconLocation = {icon}; \
             $l.Description = 'Dibujos que tiemblan solos - by niocat'; $l.Save();",
            exe = ps_quote(exe),
            dir = ps_quote(&PathBuf::from(exe).parent().map(|p| p.display().to_string()).unwrap_or_default()),
            icon = ps_quote(&format!("{exe},0")),
        );
    }
    run("powershell.exe", &["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script])
}

#[cfg(windows)]
fn uninstall_entry(exe: &str) {
    let k = UNINSTALL_KEY;
    let size_kb = std::fs::metadata(exe).map(|m| m.len() / 1024).unwrap_or(0).to_string();
    let dir = PathBuf::from(exe).parent().map(|p| p.display().to_string()).unwrap_or_default();
    let un = format!("\"{exe}\" --desinstalar");
    let icon = format!("{exe},0");
    let set = |name: &str, kind: &str, val: &str| run("reg", &["add", k, "/v", name, "/t", kind, "/d", val, "/f"]);
    set("DisplayName", "REG_SZ", NAME);
    set("DisplayVersion", "REG_SZ", env!("CARGO_PKG_VERSION"));
    set("Publisher", "REG_SZ", "Niocat");
    set("DisplayIcon", "REG_SZ", &icon);
    set("InstallLocation", "REG_SZ", &dir);
    set("UninstallString", "REG_SZ", &un);
    set("EstimatedSize", "REG_DWORD", &size_kb);
    set("NoModify", "REG_DWORD", "1");
    set("NoRepair", "REG_DWORD", "1");
}

/// Instala (o reinstala) desde esta copia. Devuelve un error legible si algo falla.
pub fn install() -> Result<(), String> {
    #[cfg(windows)]
    {
        let dir = install_dir().ok_or("No encontré la carpeta de programas")?;
        let dst = dir.join(EXE);
        let cur = std::env::current_exe().map_err(|e| e.to_string())?;
        if !same(&cur, &dst) {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            std::fs::copy(&cur, &dst).map_err(|_| "No pude copiar la app (¿la versión instalada está abierta? ciérrala y prueba otra vez)".to_string())?;
        }
        let exe = dst.display().to_string();
        if !shortcuts(&exe, true) {
            return Err("No pude crear los accesos directos".into());
        }
        uninstall_entry(&exe);
        crate::settings::register_dan_files();
        Ok(())
    }
    #[cfg(not(windows))]
    Err("Solo en Windows".into())
}

/// Al abrir la copia instalada: repara el acceso de Inicio y pone al día la versión que muestra
/// Windows (después de una actualización). En segundo plano.
pub fn refresh_if_installed() {
    #[cfg(windows)]
    if running_installed() {
        std::thread::spawn(|| {
            let Some(exe) = installed_exe() else { return };
            let exe = exe.display().to_string();
            uninstall_entry(&exe);
            let start_menu = std::env::var_os("APPDATA")
                .map(|d| PathBuf::from(d).join(r"Microsoft\Windows\Start Menu\Programs").join(format!("{NAME}.lnk")));
            if start_menu.is_some_and(|p| !p.exists()) {
                shortcuts(&exe, false);
            }
        });
    }
}

/// `DrawAnimate-Niocat.exe --desinstalar` (lo llama «Aplicaciones instaladas» de Windows).
pub fn uninstall() {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MessageBoxW(h: *mut std::ffi::c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
        }
        let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        const MB_YESNO: u32 = 0x4;
        const MB_ICONQUESTION: u32 = 0x20;
        const IDYES: i32 = 6;
        let ok = unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                w("¿Quitar DrawAnimate de esta PC?\n\nTus proyectos .dan y lo que exportaste no se borran.").as_ptr(),
                w("Desinstalar DrawAnimate").as_ptr(),
                MB_YESNO | MB_ICONQUESTION,
            )
        };
        if ok != IDYES {
            return;
        }
        let script = format!(
            "Remove-Item -LiteralPath (Join-Path ([Environment]::GetFolderPath('Programs')) '{NAME}.lnk') -ErrorAction SilentlyContinue;\
             Remove-Item -LiteralPath (Join-Path ([Environment]::GetFolderPath('Desktop')) '{NAME}.lnk') -ErrorAction SilentlyContinue"
        );
        run("powershell.exe", &["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script]);
        run("reg", &["delete", UNINSTALL_KEY, "/f"]);
        run("reg", &["delete", r"HKCU\Software\Classes\DrawAnimate.Proyecto", "/f"]);
        run("reg", &["delete", r"HKCU\Software\Classes\.dan", "/f"]);
        if let Some(d) = std::env::var_os("APPDATA") {
            let _ = std::fs::remove_dir_all(PathBuf::from(d).join(DIR));
        }
        // la carpeta del programa se borra cuando este proceso ya cerró
        if let Some(dir) = install_dir() {
            use std::os::windows::process::CommandExt;
            const NO_WINDOW: u32 = 0x0800_0000;
            let _ = std::process::Command::new("cmd")
                .args(["/c", &format!("ping -n 3 127.0.0.1 >nul & rmdir /s /q \"{}\"", dir.display())])
                .current_dir(std::env::temp_dir()) // si arranca dentro de la carpeta, no puede borrarla
                .creation_flags(NO_WINDOW)
                .spawn();
        }
        crate::settings::notify_shell();
    }
}
