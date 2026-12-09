# ADR 005 · Documentación, evidencias y orden de entrega

[English](../../en/architecture/005-documentation-and-evidence.md) · [Português (Brasil)](../../pt-BR/architecture/005-documentation-and-evidence.md) · **Español**

**Estado:** proceso objetivo, construido junto con cada funcionalidad.

## Decisión

Mantener Markdown en el monorepo. El inglés es la fuente editorial y el idioma predeterminado del código, las herramientas y los materiales de contribución. Publicar la documentación en inglés, portugués de Brasil y español. Actualizar las ediciones afectadas en la misma solicitud de cambios. Conservar el idioma original de los datos de prueba y los resultados históricos de las mediciones.

Construir el portal estático con Docusaurus dentro del monorepo. Usar su selector de idioma, navegación y documentación por versión. Comenzar con la edición de desarrollo y, tras la primera publicación, conservar una copia por línea de versiones mantenida. Compilar los tres idiomas con GitHub Actions y alojar el resultado estático en GitHub Pages cuando estén configurados el repositorio público y el entorno de publicación. El servicio de renderización se despliega de forma independiente.

Mantener la estructura legible en GitHub en `docs/en/`, `docs/` (y `docs/pt-BR/`) y `docs/es/`, registrada en `docs/TRANSLATIONS.md`. La compilación del sitio prepara las páginas con identificadores de documento iguales en el directorio predeterminado y en `i18n/<locale>/docusaurus-plugin-content-docs/current/`. Retirar de las páginas preparadas la fila de enlaces de idioma del repositorio y usar el selector del portal. Conservar los enlaces internos de cada idioma para que Docusaurus los resuelva en cada copia de versión.

Generar la referencia de Rust con `rustdoc` y la de HTTP a partir de la especificación OpenAPI de la versión. Publicar ambas referencias junto al manual correspondiente. Cada versión publica el paquete de referencias y sus sumas de verificación junto con los artefactos del lanzamiento. Cada despliegue en Pages reúne las versiones mantenidas a partir de esos paquetes y falla si falta una entrada del manifiesto o su suma no coincide. Las guías de SDK usan ejemplos de sus propios paquetes y los ejecutan en CI. La búsqueda debe distinguir el idioma y la versión. Elegir y verificar el índice al implementar el portal.

| Sección | Contenido |
|---|---|
| Primeros pasos | Instalación por interfaz, PDF mínimo, requisitos y limitaciones de la versión |
| Guías | Documentos paginados, fuentes, recursos, diagnósticos, perfiles y ejemplos ejecutables |
| Referencia | Tipos, formatos, errores, propiedad de memoria, concurrencia, versiones y plataforma soportada |
| Operación y contribución | Protocolo, configuración, migración, seguridad, observabilidad, arquitectura, roadmap y reproducción de evidencias |

Cada cambio de comportamiento público actualiza, según proceda, referencias, guía, ejemplos, changelog y matriz de cobertura en el mismo PR. Marcar páginas e interfaces futuras como planificadas. Los ejemplos de recursos publicados generan PDF en ambiente limpio. CI verifica enlaces, construcción, referencia, ejecución y resultado. Incluir una prueba negativa del gate y evaluación de accesibilidad conforme a [documentación y experiencia](../roadmap/documentation-experience.md).

## Secuencia de implementación y aceptación

| Marco | Entrega y evidencia |
|---|---|
| [Fundamentos, factura y paginación](../roadmap/foundations-invoice-pagination.md) | Evolucionar el texto, diseño, factura y tablas largas por el camino nativo. Probar etapas y casos positivos, negativos, fronteras y regresiones de paginación. Validar estructura, texto y raster con lectores independientes. |
| [documentos y rendimiento](../roadmap/documents-performance-production-pdf.md) | Ampliar recursos de documentos y medir candidatos con fidelidad demostrada. Preservar fallas en los denominadores y usar ambiente dedicado para el gate de costo y latencia. |
| [resiliencia y producción](../roadmap/documents-performance-production-pdf.md#resiliencia-y-producción) | Incorporar límites desde los fundamentos. Homologar aislamiento, recursos bloqueados, protocolo, operación, estado de jobs y recuperación bajo fallas. |
| [perfiles PDF–publicación avanzada](../roadmap.md#hitos-y-especificaciones-detalladas) | Validar perfiles PDF, plataforma web y publicación avanzada según sus matrices. Incluir el entorno de ejecución y la condición de preparación para imprimir de compatibilidad web, además de las interacciones con fragmentación y semántica PDF. |
| [escala distribuida y evolución](../roadmap/web-publishing-ecosystem.md#escala-distribuida-y-evolución) | Validar portabilidad, ABI, bindings, SDKs y mejoras. Ejecutar los mismos datos de prueba después de la instalación en ambientes limpios e incluir errores, concurrencia y ownership. Ejercitar la carga abierta, duplicados, pérdida de concesión, cancelación concurrente y recuperación. |
| [documentación y experiencia](../roadmap/documentation-experience.md) | Entregar documentación con cada interfaz. El cierre de escala distribuida y evolución exige la conclusión de documentación y experiencia. |

La tabla agrupa entregas por dependencia técnica. La fixture integral de tipografía de capacidades para documentos reales depende de bidi en compatibilidad web, y la población JavaScript de rendimiento y escala depende del runtime de compatibilidad web. perfiles PDF hasta documentación pueden avanzar en paralelo cuando sus dependencias estén disponibles.

Cada matriz declara versiones, configuración, casos y evidencias. Los [criterios de roadmap](../roadmap/validation.md) rigen la fidelidad, el desempeño y la conclusión. El [benchmark](../benchmark.md) y los [gates actuales](../quality.md) continúan describiendo la infraestructura ya disponible.

## Alternativas y consecuencias

Mantener un portal en repositorio propio permitiría publicación independiente, con riesgo de divergencia entre ejemplos y código. Generar el sitio web de la misma revisión de los componentes facilita la revisión conjunta. Playwright utiliza Docusaurus para organizar guías de SDK por lenguaje, y React Native utiliza versiones de documentación por release. Hugo con Docsy atiende portales multilingües como Kubernetes. Starlight ofrece internacionalización y usa extensiones para versionamiento. Docusaurus reúne las dos capacidades necesarias para el proyecto, con costo de mantenimiento de los snapshots y de las traducciones.

Referencias: [Docusaurus — internacionalización](https://docusaurus.io/docs/i18n/introduction), [versionamiento](https://docusaurus.io/docs/versioning), [GitHub Pages con Actions](https://docs.github.com/en/pages/getting-started-with-github-pages/using-custom-workflows-with-github-pages), [Playwright](https://github.com/microsoft/playwright.dev/blob/main/README.md), [React Native](https://github.com/react/react-native-website/blob/main/README.md), [Kubernetes](https://github.com/kubernetes/website), [Starlight](https://starlight.astro.build/resources/plugins/).
