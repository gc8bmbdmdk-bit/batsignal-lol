//! Le serveur relais (adresse + clé publique Supabase) est intégré à l'app à
//! la compilation. Il vient des variables BATSIGNAL_SUPABASE_URL /
//! BATSIGNAL_SUPABASE_KEY (GitHub Actions), sinon du fichier relais.json.
fn main() {
    println!("cargo:rerun-if-changed=relais.json");
    println!("cargo:rerun-if-env-changed=BATSIGNAL_SUPABASE_URL");
    println!("cargo:rerun-if-env-changed=BATSIGNAL_SUPABASE_KEY");
    let fichier: serde_json::Value = std::fs::read_to_string("relais.json")
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    for (var, cle) in [("BATSIGNAL_SUPABASE_URL", "url"), ("BATSIGNAL_SUPABASE_KEY", "cle")] {
        let v = std::env::var(var)
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| fichier[cle].as_str().map(String::from))
            .unwrap_or_default();
        if !v.trim().is_empty() {
            println!("cargo:rustc-env={var}={}", v.trim());
        }
    }
    tauri_build::build()
}
