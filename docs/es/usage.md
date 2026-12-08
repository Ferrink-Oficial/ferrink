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

El crate no está publicado y su API es experimental. `NativeRenderer` también implementa `Renderer` para una ruta de archivo. El prototipo no implementa CSS, atributos, tablas, imágenes ni scripts; rechaza texto fuera de Windows-1252. El tratamiento de espacios y saltos es simplificado y Helvetica no está incrustada. No es adecuado para producción ni para el corpus actual. `NativeRenderer` lee directamente la ruta proporcionada: todavía no hay sandbox ni límites de entrada, CPU o memoria. No use rutas o contenido no confiables sin aislamiento externo adecuado.

### Medición y límites del texto nativo

El ancho disponible es de 511 pt en una página de 595 pt, con márgenes de 42 pt y Helvetica de 10 pt. El ajuste de línea suma avances fijos de Helvetica estándar en unidades de 1/1000 em, sin kerning; las palabras largas se dividen por byte Windows-1252. Los espacios ASCII consecutivos se reducen a uno, los espacios en los bordes de línea se descartan y los saltos vacíos no se conservan. Los espacios no ASCII no son oportunidades de corte. La tabla usa las métricas `WX` del [AFM Helvetica 002.000 de Adobe](https://github.com/foliojs/pdfkit/blob/master/lib/font/data/Helvetica.afm), mapeadas a WinAnsiEncoding; la [especificación AFM de Adobe](https://adobe-type-tools.github.io/font-tech-notes/pdfs/5004.AFM_Spec.pdf) define estas unidades. La fuente no está incrustada: el lector PDF puede sustituirla con diferencias visuales, y los avances no garantizan los límites de tinta (ink bounds).

No hay selección de fuentes, shaping, kerning, bidi ni soporte Unicode general. Los caracteres fuera de Windows-1252 y los caracteres de control no admitidos se rechazan, y los caracteres especiales pueden representarse o extraerse de forma distinta según el lector. El PDF usa WinAnsiEncoding sin mapa ToUnicode: la extracción depende del lector y no está garantizada para todos los caracteres. M1 sigue abierto.

Para una verificación independiente limitada, instale `pypdf==7.3.1` y `reportlab==5.1.3` en un entorno aislado, ejecute `cargo build --locked --release -p pdf-worker` y `python tests/native_pdf_validation.py`. La prueba usa `pypdf` para estructura y extracción, y ReportLab para comprobar los anchos; no sustituye al gate visual ni de dos lectores de M1.

## Worker persistente

Compile con `cargo build --locked -p pdf-worker` e inicie `target/debug/pdf-worker --native`. Envíe líneas JSON con rutas absolutas y lea la longitud decimal y los bytes PDF según el [protocolo](worker-protocol.md). La salida estándar contiene datos binarios enmarcados, no directamente un archivo PDF. Un error de entrada o renderización termina el proceso. `--delegate` integra otro proceso y no es renderización nativa.

## Otros lenguajes

Los bindings para Python, JavaScript/TypeScript, C, Java, Go y .NET están planeados, pero todavía no disponibles. Cualquier lenguaje capaz de iniciar subprocesos puede implementar el protocolo documentado; eso no constituye un SDK oficial. Se añadirán y probarán ejemplos para cada integración.
