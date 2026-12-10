# ADR 004 · Distribución y ciclo de vida

[English](../../en/architecture/004-distribution.md) · [Português (Brasil)](../../pt-BR/architecture/004-distribution.md) · **Español**

**Estado:** política objetivo de publicación de **Ferrink** (*Ferrum + Ink* — *"The open-source document engine, built in Rust"*). El proyecto se publicará como código abierto bajo la licencia **`Apache-2.0`**, apuntando a la organización `github.com/ferrink`, el crate y la CLI `ferrink`, y los dominios `ferrink.dev` / `ferrink.rs`.

## Decisión

Publicar cada interfaz a partir de commits identificables y artefactos inmutables. Exponer para diagnóstico la versión del motor y las funciones incluidas en la compilación. Usar etiquetas con el formato `<surface>/v<version>` y un registro de cambios por familia de artefactos. Aplicar SemVer a las API públicas declaradas y señalar el estado experimental antes de 1.0. Versionar la ABI y los protocolos como contratos independientes con una matriz de compatibilidad pública.

| Superficie | Política de release |
|---|---|
| Motor, fachada Rust y ABI | Crate público `ferrink` (respaldado internamente por `render-core`) con una versión identificable del motor por build. El cambio incompatible de la ABI exige una versión mayor de la ABI e identificación correspondiente en el header y en la carga de la biblioteca. |
| Bindings locales (`Ferrink SDK`) | Coordinar el release con la versión del motor integrada o soportada. Identificar la versión del binding y de la engine en el diagnóstico. Verificar la ABI antes de usar bibliotecas cargadas por separado. |
| CLI (`ferrink`), worker e imágenes | Distribuir la CLI `ferrink` (`render`, `validate`, `inspect` y, tras la consolidación, `merge`), el binario `pdf-worker`, checksums e imágenes por digest. Documentar engine y protocolos incluidos. El protocolo local actual tiene contrato separado de la API HTTP. |
| Servicio (`Ferrink Cloud`) y SDKs HTTP | Versionar clientes por separado, con una pista de versiones de la API probadas. Usar nueva versión principal de la API para cambios incompatibles. Durante la migración, publicar el plazo de migración y los criterios de retirada de la versión antigua. |
| Benchmarks, QA y Ecosistema | Mantener **Ferrink Bench** (`pdfbench`) e informes de conformidad **Ferrink QA** vinculados a los hashes exactos del motor; superficies visuales/empresariales (**Ferrink Studio**, **Ferrink Enterprise**) permanecen planificadas fuera del contrato central `Apache-2.0`. |
| Documentación | Asociar manual y referencia a las versiones publicadas en `ferrink.dev` / `ferrink.rs`. Identificar de forma visible el contenido de desarrollo. |

Antes de la publicación abierta, los mantenedores incluyen en la raíz el archivo `LICENSE` (`Apache-2.0`), `NOTICE` (cubriendo fuentes distribuidas, fixtures de WPT y atribuciones de terceros), responsables, la política de contribución (`CONTRIBUTING.md`) y el canal privado de seguridad (`SECURITY.md`). Antes de empaquetar binarios nativos o WebAssembly, revisar la compatibilidad de licencias y obligaciones de distribución de bibliotecas, fuentes y fixtures incluidas frente a `Apache-2.0`. Antes de lanzar cada familia de paquetes, responsables de la integración confirman la propiedad de los nombres y registros, credenciales de menor privilegio, versiones de toolchain y runtimes, y matriz de plataformas y arquitecturas. Linux, Windows, macOS y WebAssembly (`wasm32` / WASI) son objetivos de roadmap. La matriz publicada lista solo combinaciones reproducidas. Crates, paquetes WASM, wheels, npm, Maven, módulos Go, NuGet, archivos C e imágenes siguen la distribución nativa descrita en los ADRs correspondientes.

Construir en CI con fuentes, assets y dependencias versionadas. Validar instalación a partir de los artefactos empaquetados, incluyendo carga nativa, ejemplo mínimo y prueba de error. Para cada artefacto de release, registrar hash, SBOM y procedencia. Firmar binarios, bibliotecas e imágenes de release. Identificar imágenes por el digest publicado. La publicación depende del pipeline y de las identidades habilitadas. Mantener los artefactos de la última versión homologada. Para el servicio, probar actualización y rollback conservando la lectura de jobs existentes, y promover motor por template en modo sombra y canario conforme [calidad](../quality.md).

## Alternativas y consecuencias

Una versión única para todos los paquetes facilitaría la identificación de un lote, con una recuperación innecesaria de clientes remotos. Versiones por superficie requieren matriz y pruebas cruzadas, pero permiten correcciones locales. Referencia: [Semantic Versioning 2.0.0](https://semver.org/).
