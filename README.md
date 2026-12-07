# DrawAnimate · Niocat

App de escritorio para Windows para dibujar con **trazos que tiemblan solos**, como un dibujo animado
hecho a mano. Pensada para crear personajes de PNGTuber, stickers y emotes.

Hecha en Rust con [egui](https://github.com/emilk/egui).

## Descargar

Baja `DrawAnimate-Niocat.exe` del [último Release](https://github.com/EvanDavidMS/DrawAnimate-Niocat/releases/latest)
y ábrelo. No necesita instalador.

> Windows puede mostrar un aviso de SmartScreen porque el `.exe` todavía no tiene firma de código:
> "Más información" → "Ejecutar de todas formas".

## Actualizaciones

Al abrirse, la app revisa si hay una versión nueva en los Releases de este repositorio. Si la hay, la
descarga, comprueba su firma digital y te avisa para reiniciar. Solo se conecta a `github.com` y
`api.github.com`, sin datos personales. Para desactivarlo, define la variable de entorno
`DRAWANIMATE_NO_UPDATE=1`.

## Atajos

| Tecla | Acción |
|---|---|
| B / E / H | Pincel / Borrador / Mover |
| Espacio | Animar o pausar |
| Ctrl+Z / Ctrl+Y | Deshacer / Rehacer |
| Rueda | Zoom hacia el cursor |
| Botón central | Mover el lienzo |

## Créditos

- Fuente [Geist](https://vercel.com/font) (SIL Open Font License, ver `assets/fonts/OFL-Geist.txt`).
- Nombre, logo y estilo Niocat: © Niocat.
