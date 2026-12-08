# Uso actual del motor

La **engine** es el motor de renderización; la **biblioteca** lo expone a programas Rust; el **worker** es un proceso con protocolo de entrada y salida enmarcado. Esta guía describe el prototipo existente, no las funciones planeadas en el [roadmap](../roadmap.md).

## Biblioteca Rust

En el workspace, `render-core` expone `native::render_html` y `native::NativeRenderer`. Con la dependencia local `render-core`:

```rust
use render_core::native::render_html;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pdf = render_html("<p>Olá, mundo!</p>")?;
    std::fs::write("saida.pdf", pdf.as_bytes())?;
    Ok(())
}
```

El crate no está publicado y su API es experimental. `NativeRenderer` también implementa `Renderer` para una ruta de archivo. El prototipo no implementa CSS, atributos, tablas, imágenes ni scripts; rechaza texto fuera de Windows-1252. El tratamiento de espacios y saltos es simplificado, Helvetica no está incrustada y los anchos son aproximados. No es adecuado para producción ni para el corpus actual. `NativeRenderer` lee directamente la ruta proporcionada: todavía no hay sandbox ni límites de entrada, CPU o memoria. No use rutas o contenido no confiables sin aislamiento externo adecuado.

## Worker persistente

Compile con `cargo build --locked -p pdf-worker` e inicie `target/debug/pdf-worker --native`. Envíe líneas JSON con rutas absolutas y lea la longitud decimal y los bytes PDF según el [protocolo](worker-protocol.md). La salida estándar contiene datos binarios enmarcados, no directamente un archivo PDF. Un error de entrada o renderización termina el proceso. `--delegate` integra otro proceso y no es renderización nativa.

## Otros lenguajes

Los bindings para Python, JavaScript/TypeScript, C, Java, Go y .NET están planeados, pero todavía no disponibles. Cualquier lenguaje capaz de iniciar subprocesos puede implementar el protocolo documentado; eso no constituye un SDK oficial. Se añadirán y probarán ejemplos para cada integración.
