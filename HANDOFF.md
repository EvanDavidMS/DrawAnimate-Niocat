# DrawAnimate-Niocat — HANDOFF

> **Lee esto completo antes de tocar el código.** Última actualización: 2026-12-07.
> Versión publicada: **v0.2.0** (11 dic: Referencia, Exportar, Guardar/Abrir, paneles nuevos) · repo **público** <https://github.com/EvanDavidMS/DrawAnimate-Niocat>
> · descarga: <https://github.com/EvanDavidMS/DrawAnimate-Niocat/releases/latest>

App de escritorio (Windows) en Rust para dibujar con **trazos que tiemblan** ("boiling lines",
estilo dibujo animado a mano). Objetivo principal: crear el personaje **PNGTuber** de Evan
(los 4 frames de `~\Downloads\Personaje\Mini`) y exportarlo con fondo transparente para PNGTuber Plus.
Inspirada en la idea de apps tipo Doodraw, pero es una app propia: nombre, UI y código propios.

- Carpeta: `C:\Users\PC\Proyectos\DrawAnimate-Niocat`
- Stack: Rust 2024 + `eframe`/`egui` 0.38. Sin instalador: un solo `.exe` (`DrawAnimate-Niocat.exe`).
- **No es Tauri.** Evan pidió "release con Tauri para que se actualice"; se acordó (7 dic) mantener egui
  y hacer un actualizador propio que funciona igual que el de TaskAI (ver "Releases y actualizaciones").
- Entrada: **ratón** (Evan no usa tableta → presión de lápiz NO es prioridad).
- Ejecutar en desarrollo: `cargo run --release` (en debug el actualizador está apagado).

## Releases y actualizaciones (automático)

**Para publicar una versión nueva:** `.\publicar.ps1 0.2.0` (en la carpeta del proyecto). El script sube la
versión en `Cargo.toml`, corre las pruebas, hace commit, crea la etiqueta `v0.2.0` y la sube. Con la etiqueta,
GitHub Actions (`.github/workflows/release.yml`) compila en `windows-latest`, comprueba que la llave del
secreto sea la pareja de la pública, firma el `.exe` y publica el Release con `DrawAnimate-Niocat.exe` +
`DrawAnimate-Niocat.exe.sig`. Tarda ~5–8 min.

**Cómo se actualiza la app** (`src/updater.rs`): al abrir, en un hilo aparte, pide
`api.github.com/repos/EvanDavidMS/DrawAnimate-Niocat/releases/latest`. Si la etiqueta es mayor que
`CARGO_PKG_VERSION`, descarga el `.exe` y su `.sig`, **verifica la firma ed25519** con `PUBKEY_B64`,
reemplaza el ejecutable con `self_replace` y muestra un aviso arriba (baja con rebote): "Descargando la
versión…" → "La versión X está lista" + botón **Reiniciar**. Si algo falla, no muestra nada (`State::Failed`).
Se apaga con `DRAWANIMATE_NO_UPDATE=1`.
**Probado de punta a punta el 7 dic** (copia v0.1.0 → se actualizó sola a v0.1.1 y reinició con el logo nuevo).
Ojo (bug arreglado en v0.1.2): en Windows `self_replace` renombra el .exe en uso y después `current_exe()` apunta al
archivo VIEJO renombrado; por eso la ruta se guarda al abrir (`EXE_PATH`) y **Reiniciar** abre esa. Las v0.1.0/0.1.1
tienen el bug (al reiniciar abren la versión vieja); cerrando y abriendo a mano ya corre la nueva. El repo DEBE seguir público (si no, la app no puede descargar).

**Llaves de firma (importante):**
- Privada: `C:\Users\PC\.drawanimate\firma-actualizaciones.key` (32 bytes en base64). **Nunca** va al repo
  (`.gitignore` tiene `*.key`). También está en el secreto de GitHub `DRAWANIMATE_SIGNING_KEY`.
  **Evan debe respaldarla**: si se pierde, las copias instaladas dejan de aceptar actualizaciones.
- Pública: `PUBKEY_B64` en `src/updater.rs`. Ver con `cargo run --release --bin firmar -- --pub`.
- `src/bin/firmar.rs` firma un archivo (`firmar <archivo>` → `<archivo>.sig`); lee la llave de la variable
  `DRAWANIMATE_SIGNING_KEY` o del archivo local.
- Prueba `local_key_matches_pubkey` (en `updater.rs`) comprueba que la llave local y la pública coinciden.

**Sin firma de código de Windows:** el `.exe` muestra SmartScreen la primera vez ("Más información" →
"Ejecutar de todas formas"). Si algún día se quiere quitar: SignPath Foundation como en TaskAI (requiere
licencia OSI; este repo todavía **no tiene licencia** → decidir con Evan).

## Cómo funciona el temblor
- Cada trazo se guarda como **lista de puntos** (vectorial), no píxeles.
- Al dibujar se generan N "variantes" (por defecto 3) desplazando cada punto con ruido suave
  determinista (hash de semilla del trazo + posición a lo largo del trazo + índice de variante).
- Se alternan las variantes a X fps (por defecto 10). Como el ruido es determinista,
  el bucle es perfecto → ideal para PNGTuber.
- Ajustes por capa: intensidad (px), velocidad (fps), nº de variantes (2–6) + presets Suave/Normal/Loco.

## Estado actual (v0.1.0)
Ya funciona: pincel, borrador por trazo, mover (H o botón central), zoom con rueda hacia el cursor,
+/−/"Ajustar" animados, deshacer/rehacer (Ctrl+Z/Y), paleta de 16 colores + selector desplegable
("Más colores"), grosor, capas (seleccionar, doble clic para renombrar, ocultar, subir, borrar, nueva,
opacidad), temblor por capa, play/pausa (Espacio), Nuevo (borra todo, se puede deshacer), tema
claro/oscuro, interruptor "Exportar sin fondo" (aún solo guarda la preferencia), actualizador.
Atajos: B pincel, E borrador, H mover, Espacio play/pausa.
**Guardar/Abrir (hecho 11 dic, publicado en v0.2.0)** — `src/project.rs`: proyecto `.dan` = JSON (serde) con
`app`/`version` (1), capas (trazos con puntos planos x,y…), ajustes de temblor, preferencias de exportación y las
**referencias incrustadas** (bytes originales en base64; `RefImage.bytes`). Escritura atómica (`.dan.tmp` → rename).
Hilo aparte con diálogo `rfd` (abre en `Downloads\Personaje`). Atajos Ctrl+S, Ctrl+Shift+S (guardar como; también
clic derecho en Guardar), Ctrl+O. Abrir con cambios sin guardar → el botón pide "¿Descartar cambios?" (2º clic).
Cambios sin guardar = `signature()` (huella barata) ≠ `saved_sig`; título de ventana "nombre • · DrawAnimate".
Al cerrar con cambios: `guard_close` cancela y baja el aviso "Tienes cambios sin guardar" (Seguir / Salir sin
guardar / Guardar y salir). Un `.dan` pasado como argumento al .exe se abre. Al abrir, las capas viejas se pliegan y
las nuevas se despliegan; el historial de deshacer se limpia. Nuevo quita la ruta del archivo.

**Exportar (hecho 11 dic, publicado en v0.2.0)** — `src/export.rs` + `export_popover` en `main.rs`: el botón abre un
panel que baja con rebote (clic fuera / Esc lo cierra). Formatos: **Secuencia** (carpeta, `frame_01.png`…),
**Tira** (spritesheet horizontal, para PNGTuber Plus; es el predeterminado), **GIF** (transparencia de 1 bit,
corte en alfa 128) y **APNG** (crate `png`). Tamaño 100/50/25 %, Sin fondo (mismo ajuste que en Lienzo), Recortar al
dibujo (caja de todos los frames + 6 px). Rasteriza con `tiny-skia` (cada capa en su pixmap y luego con su opacidad;
trazos con extremos redondos). Bucle perfecto: fps = el mayor de las capas, frames = mcm de los periodos
(variantes/fps) — `export::timing`, máx. 240. Solo capas visibles; la referencia nunca. Hilo aparte, progreso en el
botón; luego "Mostrar en carpeta". Pruebas en `export::tests` (escriben los 4 formatos en %TEMP%).

**Referencia (hecha 11 dic, publicada en v0.2.0)** — `src/reference.rs` + `reference_section` en `main.rs`:
botón "Referencia" (diálogo `rfd`, varias imágenes, abre en `Downloads\Personaje\Mini`), arrastrar imágenes a la
ventana, o pasarlas como argumentos al .exe. Se decodifican en un hilo (png/jpg/webp/bmp, máx. 2048 px) y llegan
por canal (`poll_refs`). Se dibujan debajo de los trazos, encajadas en el lienzo; **no se exportan**.
Panel: miniaturas (clic = cuál se ve, cruce suave; × quita; + añade), ojo, Opacidad (35 %), Tamaño, **Mover**
(arrastrar la referencia en el lienzo; "Listo" para salir; B/E/H también salen) y Centrar. `grow()` anima la altura
de la sección. Estado NO se guarda aún (entrará en el `.dan` de Guardar/Abrir).

## Siguiente sesión (acordado con Evan: "las demás cosas las mejoramos en la siguiente sesión")
1. ~~Referencia~~ (hecha).
2. ~~Exportar~~ (hecho).
3. ~~Guardar/Abrir~~ (hecho). Pendiente opcional: asociar `.dan` a la app en Windows (doble clic).
4. Después: relleno, cuentagotas, deshacer que sobreviva a cambios de capas (hoy borrar/subir capa limpia el
   historial), recordar tema y ventana entre sesiones.
Cada cambio publicado → `.\publicar.ps1 0.x.y` y las copias instaladas se actualizan solas.

**Rendimiento (11 dic):** la app NO repinta a 60 fps fijo: al final de `ui()` pide el siguiente repintado justo
cuando cambia el frame de temblor de alguna capa visible con trazos (≈0,2 % de un núcleo animando, ~0 vacía).
Los puntos de frames de la barra inferior están quietos (Evan: el que saltaba distraía). Cursor del pincel = solo
la bolita (`CursorIcon::None`).

**Rediseño de paneles (11 dic, pedido de Evan, estilo Photoshop)** — `src/panels.rs`:
- Derecha: panel fijo **Capas** (todo el alto, scroll) + a su izquierda una **barra de iconos** (Pincel, Temblor,
  Referencia, Lienzo) que abre **paneles flotantes** (`Flyout`, uno a la vez, rebote; clic fuera/Esc cierra). El
  círculo de color del dock izquierdo también abre Pincel.
- Capas: **arrastrar** la fila para reordenar (asa ⋮⋮, fila levantada con sombra, hueco animado, ranura más
  cercana) + flechas subir/bajar + borrar. Nueva capa nace encima de la activa.
- **Deshacer por `uid` de capa** (no por índice): reordenar/borrar capas ya no borra el historial.
- Renombrar = ventanita centrada (`rename_modal`) con el resto oscurecido, texto seleccionado, Enter/Esc.
- Mover referencia = modo enfoque (`ref_focus`): todo menos el lienzo se oscurece, aviso arriba con "Listo";
  manda sobre la herramienta mano; la rueda cambia el tamaño de la referencia; clic fuera/Esc/Enter termina.
- **Lienzo editable**: presets (500², 1000², 2000², 16:9, 9:16, 4:3) + sliders ancho/alto (100–4000) + Aplicar;
  el dibujo se recentra; se puede deshacer (`Action::Resized`); se guarda en el `.dan` (`canvas`). El papel
  crece animado (`glide`) y la vista se reajusta.
- Miniaturas de referencia: posiciones animadas relativas a su cuadrícula (antes se quedaban atrás al hacer scroll).
- Icono luna: dos curvas sueltas (el contorno cerrado hacía picos en modo oscuro).
- `anim::anim_set` coloca una animación en un valor al instante.

## Diseño — estilo Niocat Components (OBLIGATORIO)
Base: `Documents\Proyectos Web\niocat Components\HANDOFF.md` secciones 2 (estilo) y 3 (movimiento).
- Monocromo cerámica: arena `#E7E7DD` (fondo), `#FFFFF7` (tarjetas), tinta `#1D1D1B`; oscuro `#121211`/`#1D1D1B`/`#F3F3EA`.
  Sin colores de acento en la interfaz (la paleta del pincel sí tiene color: es contenido).
- Lo seleccionado va invertido (tinta de fondo, texto claro). Todo muy redondeado, sombras suaves.
- Fuente Geist (`assets/fonts`, licencia OFL incluida). **Logo = pincel con destellos** que dio Evan el 7 dic
  (`assets/logo-original.png`), recortado a cuadrado redondeado en `assets/logo.png` (cabecera), `icon-192.png`
  (ventana) y `app.ico` (icono del .exe, incrustado con `build.rs` + `winresource`). Ya no se usa el gato. Etiquetas en minúscula normal, nunca MAYÚSCULAS espaciadas.
- El papel del lienzo es **BLANCO siempre** (Evan pidió quitar el fondo de cuadros); "Exportar sin fondo"
  decide la transparencia al exportar.
- Claro/oscuro con interruptor sol→luna; el cambio de tema se anima (.45 s).
- Regla de Evan: **"todo smooth, 0 parpadeos, 0 cambios de golpe"**. Aplicado: hover = fondo/elevación suave,
  press = encoge; indicador de herramienta y segmentado se deslizan con rebote; sliders persiguen su valor
  (glide); capas nacen desplegándose y se van plegando (primero se apaga el contenido); textos que cambian
  cruzan (fade + desplazamiento); confirmaciones en el mismo botón; entrada escalonada al abrir; barra
  inferior y aviso de actualización entran con rebote.

## Código
- `src/main.rs`: App, lienzo, panels (`top_bar`, `tool_dock`, `right_panel` → secciones, `canvas`,
  `bottom_bar`), aviso de actualización (`update_notice`).
- `src/anim.rs`: curvas cubic-bezier del HANDOFF Niocat (`Curve::Bounce/BounceSoft/Panel/Content/Height/
  InOut/Ease/EaseIn`), `anim`, `anim_bool`, `glide`, `since`, `swap_text`. Estado guardado en
  `ctx.data` por `Id`; piden repintado mientras corren.
- `src/theme.rs`: tokens claro/oscuro mezclables, `knob_shadow`/`soft_shadow`, fuentes, estilo egui.
- `src/icons.rs`: iconos vectoriales en cuadrícula de 24 pintados a mano (la fuente no tiene todos los glifos).
- `src/widgets.rs`: `pill`, `pill_sized`, `round_icon`, `slider`, `segmented`, `theme_switch`, `section`.
- `src/updater.rs` + `src/bin/firmar.rs`: actualizaciones firmadas.

## Notas técnicas egui 0.38 (cambió la API)
- `eframe::App` usa `fn ui(&mut self, ui: &mut egui::Ui, frame)` (no `update`).
- Paneles: `egui::Panel::top/bottom/left/right(..).exact_size(..).show_separator_line(false).show(ui, ..)`
  (ya no existen `TopBottomPanel`/`SidePanel`). `CentralPanel::show(ui, ..)`.
- `TextEdit::frame(egui::Frame::NONE)`; `Id::new` está deprecado → `Id::unique`.
- `Visuals` ya no tiene `code_bg_color`. `ctx.content_rect()` = área de la ventana.
- Para lanzar la app desde Claude: `Start-Process explorer.exe -ArgumentList <ruta del exe>`
  (así no hereda variables como NO_COLOR).

## Notas
- Commits sin trailers Co-Authored-By de Claude.
- `.\publicar.ps1` usa `git push`: pedir permiso a Evan antes de publicar algo que él no pidió.
