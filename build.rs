// Icono y datos del .exe en Windows (lo que se ve en el Explorador y la barra de tareas).
fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/app.ico");
        res.set("ProductName", "DrawAnimate · Niocat");
        res.set("FileDescription", "DrawAnimate · Niocat");
        res.compile().expect("no pude incrustar el icono");
    }
}
