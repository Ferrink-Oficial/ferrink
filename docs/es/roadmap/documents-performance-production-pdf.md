# documentos reales hasta perfiles PDF: documentos, rendimiento, producción y PDF

Los elementos son obligatorios y siguen el [contrato de validación](validation.md). Los valores aún no definidos deben aprobarse y versionarse antes de la ejecución; su ausencia mantiene el elemento abierto.

## Funciones para documentos reales

**Objetivo:** renderizar los casos de documento y medios del corpus y plantillas reales representativas con comportamiento especificado.

- [x] **Imágenes y recursos:** PNG, JPEG, transparencia, dimensiones, relación de aspecto, fuentes y rutas relativas; caché por contenido y política de resolución. **Micro:** dimensiones, corrupción, límites y recursos faltantes; **macro:** `images` y fixtures con recursos locales pasan comparación visual, enlaces y límites, sin acceso no autorizado.
- [x] **SVG:** formas, trazados, transformaciones, texto, recorte, degradados y fuentes según fixtures de conformidad. **Micro:** geometría y propiedades de cada primitiva; **macro:** `svg` y casos con combinaciones, bordes y saltos pasan comparación raster y verificación de contenido vectorial cuando se exija.
- [x] **Texto y diseño de documento:** párrafos largos, listas, secciones, alineación, huérfanas/viudas, bloques indivisibles, saltos explícitos, columnas, etiquetas y tablas con `rowspan`/`colspan`. **Micro:** casos mínimos por regla e interacciones con límites; **macro:** `contract`, `page-breaks`, `table-spans`, `columns` y `labels` pasan sin pérdida, con páginas, geometría y texto esperados.
- [ ] **Tipografía y navegación:** familias, pesos, cursiva, enlaces internos/externos, marcadores y metadatos; semántica preservada. **Micro:** selección/fallback y destinos; **macro:** `typography` para las funciones declaradas y documentos de navegación se extraen y abren en lectores independientes. El bidi complejo debe cumplir compatibilidad web. *(Estado: familias, pesos, cursiva nativa/oblicua, `typography_ltr`, enlaces `#id`/`https://`/`http://`/`mailto:`, marcadores `/Outlines` y metadatos `/Info` están implementados y pasan `tests/real_document_validation.py`; el árabe RTL en `typography` sigue rechazándose en modo estricto (`bidi-rtl-unsupported`) hasta el soporte bidi de compatibilidad web.)*
- [x] **Corpus real y cobertura:** versionar un catálogo no vacío de plantillas anonimizadas, fuentes, recursos, expectativas y tolerancias, cubriendo documentos cortos, largos y gráficos. **Micro:** casos negativos por función; **macro:** cada plantilla pasa los gates; publicar matriz de conformidad y casos pendientes. Documentar la selección por sí sola no concluye este elemento. (`corpus/real/catalog.json`, `tests/real_document_thresholds.json`, `tests/real_document_validation.py`, [matriz de compatibilidad](../compatibility.md).)

**Conclusión:** todos los elementos y fixtures citados pasan, incluidos los componentes de texto necesarios; la matriz de cobertura y los informes se publican. Donde el fixture `typography` exige bidi, su aprobación completa depende de compatibilidad web y no puede declararse antes.

## Rendimiento y escala

**Objetivo:** demostrar ventaja para una población definida sin sacrificar corrección.

- [ ] **Instrumentación:** identificar trabajo, intentos, errores, fallback, fase, CPU, memoria, colas y tiempo por etapa; auditar validez estructural y semántica. **Micro:** reloj simulado, contador de fallos y agregación con casos conocidos; **macro:** inyectar corrupción, timeout y fallback y verificar denominador y costos, asegurando que no desaparezcan del informe.
- [ ] **Carga:** cargas abiertas/cerradas, concurrencia variable, saturación, ráfaga, frío/caliente y ejecución sostenida. **Micro:** simulador de llegadas con semilla y agregación exacta; **macro:** informe de rendimiento útil, latencias de cola y servicio, p50/p95/p99, memoria del cgroup y fallos para cada clase, con datos brutos.
- [ ] **Comparación y costo:** ejecutar el protocolo estadístico de [validación](validation.md), fuentes/versiones/asignaciones fijas, repetición pareada, costos completos y corrección auditada. **Micro:** fixtures con cálculos de costo e intervalos conocidos; **macro:** comparar ambas referencias compatibles y documentar la cobertura de cada una. La CI compartida no aprueba el gate de rendimiento.
- [ ] **Objetivo:** 20% menos costo por mil PDFs válidos que la referencia compatible de menor costo, sin empeorar p95, aplicando intervalos de confianza y alcance prefijados en el contrato. **Eval:** la aprobación requiere fidelidad de cada documento, evidencia estadística y ninguna exclusión indebida de fallos; cuando la condición no se demuestra permanece abierto.

**Conclusión:** todos los elementos y el gate cuantitativo pasan en un runner dedicado y la evidencia completa queda disponible. Una ganancia limitada a la población medida no significa supremacía universal.

## Resiliencia y producción

**Objetivo:** ejecutar con seguridad, previsibilidad, diagnóstico y recuperación, incluso con entradas no confiables.

- [ ] **Amenazas y aislamiento:** modelar HTML/CSS/JS/recursos maliciosos; denegar acceso por defecto a la red y archivos arbitrarios, aislar trabajos/inquilinos y resolver recursos autorizados. **Micro:** traversal, symlink, URLs, redirecciones, DNS rebinding e intentos de SSRF; **macro:** sandbox en proceso aislado con restricciones efectivas del SO demuestra ausencia de lectura de otro trabajo y de acceso externo indebido, incluso en fallback.
- [ ] **Límites:** tamaño de entrada, DOM, CSS, recursión, fuentes, imágenes descomprimidas, páginas, salida, CPU, memoria y fecha límite aplicada externamente. **Micro:** en cada límite probar por debajo, exactamente en y por encima; **macro:** procesos con bucles, bombas de descompresión, memoria excesiva y timeout se terminan y los recursos se recuperan, sin perjudicar el siguiente trabajo.
- [ ] **Contrato de biblioteca y protocolo:** versiones, framing, backpressure, mensajes de error estructurados por trabajo, cancelación, EOF y comportamiento tras fallo; mantener compatibilidad o migración explícita. **Micro:** tramas inválidas/truncadas y límites; **macro:** múltiples trabajos incluyendo error y cancelación verifican orden y recuperación, con subprocesos reales. El protocolo actual termina en error y no cumple este elemento.
- [ ] **Operación:** logs sin contenido sensible, métricas y trazado; publicación atómica, idempotencia vinculada a especificación inmutable, reintento y aislamiento. **Micro:** carrera en la clave y comparación de especificaciones; **macro:** matar el worker antes/después de escribir y confirmar, entregar duplicados y verificar un resultado correcto y ausencia de datos filtrados.
- [ ] **Publicación:** SBOM, procedencia, versiones reproducibles, política de dependencias, canario, sombra y rollback; SLOs y límites fijados antes del piloto. **Micro:** validación de manifiesto y rollback; **macro:** inyección de fallos y ejercicio auditado de canario/rollback. Validar el núcleo sin depender de un proveedor; la integración con Azure es un escenario adicional cuando exista entorno.

**Conclusión:** los límites y SLOs preaprobados se cumplen, las pruebas adversarias y de recuperación pasan y el piloto en sombra/canario con rollback produce evidencia. La documentación sin ejecución no cierra el hito.

## PDF especializado

**Objetivo:** producir PDFs accesibles y archivables para perfiles identificados, con evidencia técnica y humana.

- [ ] **PDF/A:** implementar y declarar explícitamente PDF/A-1, 2, 3 y 4, variantes soportadas y respectivos requisitos de fuentes, color, metadatos y adjuntos. **Micro:** fixtures válidos y violaciones individuales; **macro:** validar cada perfil declarado con veraPDF y otra herramienta apropiada, con casos que demuestren el fallo del validador.
- [ ] **PDF/UA:** implementar PDF/UA-1 y PDF/UA-2, árbol de estructura, etiquetas, orden lógico, idioma, encabezados, tablas, enlaces, alternativas textuales y marcado de artefactos. **Micro:** relaciones de estructura y fallos intencionales; **macro:** validación automática por perfil y revisión humana con lector de pantalla y navegación por teclado, incluyendo tablas, imágenes y enlaces. La extracción de texto por sí sola no demuestra accesibilidad.
- [ ] **Interoperabilidad:** adjuntos, formularios, metadatos, enlaces y marcadores, versiones y restricciones de los perfiles. **Micro:** estructura y destinos; **macro:** apertura y operación en lectores independientes y validación de los perfiles correspondientes.

**Conclusión:** cada perfil y función listada tiene pruebas positivas/negativas, validación independiente y, para accesibilidad, evidencia de revisión humana. Un validador automático no cubre todos los requisitos semánticos.
