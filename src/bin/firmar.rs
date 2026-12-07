//! Firma un archivo para el actualizador (ed25519).
//!
//! Uso:
//!   firmar <archivo>   → escribe <archivo>.sig (firma en base64)
//!   firmar --pub       → muestra la llave pública (va en src/updater.rs)
//!
//! La llave privada (32 bytes en base64) se lee de la variable DRAWANIMATE_SIGNING_KEY
//! o, si no existe, de %USERPROFILE%\.drawanimate\firma-actualizaciones.key.
//! NUNCA debe subirse al repositorio.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signer, SigningKey};

fn load_key() -> SigningKey {
    let b64 = std::env::var("DRAWANIMATE_SIGNING_KEY").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| {
        let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).expect("sin carpeta de usuario");
        let path = std::path::Path::new(&home).join(".drawanimate").join("firma-actualizaciones.key");
        std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("no encuentro la llave en {}", path.display()))
    });
    let bytes = STANDARD.decode(b64.trim()).expect("la llave no es base64");
    let seed: [u8; 32] = bytes.try_into().expect("la llave debe medir 32 bytes");
    SigningKey::from_bytes(&seed)
}

fn main() {
    let arg = std::env::args().nth(1).expect("uso: firmar <archivo> | --pub");
    let key = load_key();
    if arg == "--pub" {
        println!("{}", STANDARD.encode(key.verifying_key().to_bytes()));
        return;
    }
    let data = std::fs::read(&arg).expect("no pude leer el archivo");
    let sig = key.sign(&data);
    let out = format!("{arg}.sig");
    std::fs::write(&out, STANDARD.encode(sig.to_bytes())).expect("no pude escribir la firma");
    println!("firmado: {out}");
}
