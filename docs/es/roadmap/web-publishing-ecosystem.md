# compatibilidad web hasta escala distribuida: plataforma web, publicación y ecosistema

Cada elemento es obligatorio y sigue el [contrato común](validation.md). Para estándares extensos, la conclusión requiere una matriz versionada de especificaciones, versiones, pruebas y excepciones: pasar algunos ejemplos no significa soporte completo.

## Amplia compatibilidad web

**Objetivo:** ejecutar e imprimir documentos de plataforma web, incluidas páginas dinámicas, con compatibilidad demostrable.

- [ ] **HTML y DOM:** parsing HTML5, recuperación de errores, espacios de nombres, árbol y mutaciones, formularios, medios y APIs DOM necesarias para ejecutar páginas. **Micro:** pruebas de conformidad y casos inválidos; **macro:** documentos reales y suites WPT seleccionadas para CI rápida por especificación con resultados reproducibles; la suite completa aplicable se exige en el gate de conclusión, sin fallos en las capacidades declaradas.
- [ ] **CSS de navegador:** cascada, selectores, unidades, diseño inline/bloque, flex, grid, tablas, flotantes, posicionamiento, multicolumna, transformaciones, fondos, fuentes, media queries y CSSOM. **Micro:** prueba por propiedad e interacción, incluyendo saltos de página; **macro:** WPT, corpus ampliado y comparación con Chromium y WeasyPrint cuando corresponda, con métricas predefinidas.
- [ ] **Internacionalización:** Unicode, bidi, shaping, fallback, texto vertical, caracteres combinantes, ligaduras, idiomas y fuentes variables. **Micro:** pruebas Unicode oficiales versionadas, escrituras árabe, hebrea, griega, cirílica, CJK y combinaciones; **macro:** raster, orden visual y extracción lógica en lectores independientes.
- [ ] **JavaScript y ciclo de vida:** runtime y APIs web, temporizadores, eventos, módulos, red, cambios de DOM/CSS, carga asíncrona y condición de impresión. Definir reloj virtual, planificación, política de recursos, APIs disponibles y terminación. **Micro:** eventos, excepciones, promesas, temporizadores y límites con reloj fijo; **macro:** aplicaciones dinámicas con servidores locales, datos deterministas, impresión antes/después de preparación y comparación con Chromium.
- [ ] **Gráficos y medios:** canvas 2D, WebGL, imágenes, SVG, videos y fuentes web en un estado de impresión definido. **Micro:** operaciones y colores; **macro:** renderizar cuadros fijos, comparar contra referencia con tolerancias aprobadas y detectar recursos bloqueados o faltantes.
- [ ] **Conformidad integral:** mantener inventario explícito de la plataforma objetivo, especificaciones, versiones y resultados WPT, diferencias y casos no soportados; ampliar hasta cubrir el objetivo declarado. **Eval:** ejecutar la suite completa aplicable y pruebas de regresión en entorno fijado; fallo, exclusión y no ejecutado se reportan e impiden afirmar conformidad total.

**Conclusión:** todas las matrices y versiones de la plataforma objetivo deben definirse antes del gate; todos los elementos y la matriz de versión de plataforma objetivo están implementados y validados. Un subconjunto puede entregarse antes, pero no completa compatibilidad web ni sustenta una promesa de paridad total.

## Publicación avanzada

**Objetivo:** atender composición editorial compleja más allá de la impresión básica de navegador.

- [ ] **Medios paginados:** páginas nombradas, tamaños y orientaciones, páginas izquierda/derecha, cajas de margen, encabezados corrientes, notas al pie, flotantes paginados y referencias cruzadas. **Micro:** cada regla e interacción con fragmentación; **macro:** libros de prueba con encabezados, tabla de contenido y notas validados página a página.
- [ ] **Tablas y documentos largos:** fragmentación de celdas, encabezados/pies de página, filas más altas que la página, spans complejos, tablas de contenido, índices, referencias y numeración. **Micro:** casos límite y ciclos de referencias; **macro:** miles de páginas sin pérdida/duplicación, con tiempos y memoria medidos.
- [ ] **Producción gráfica:** colores y perfiles ICC, CMYK, sangrado, marcas de corte, transparencia, resolución, metadatos e incrustación de fuentes. **Micro:** objetos PDF y transformaciones de color con vectores de prueba; **macro:** validar archivos con herramientas profesionales independientes y comparar pruebas raster y separaciones según parámetros fijados.
- [ ] **Documentos avanzados:** formularios, adjuntos, firmas digitales, cifrado y metadatos cuando corresponda, observando compatibilidad con los perfiles PDF. **Micro:** estructura, validación criptográfica y reglas de perfil; **macro:** abrir, rellenar, verificar y validar en lectores independientes y probar entradas inválidas.

**Conclusión:** elementos, casos positivos y negativos y documentos de referencia pasan; se publican los detalles soportados y las restricciones normativas.

## Escala distribuida y evolución

**Objetivo:** ofrecer engine y biblioteca para uso eficiente por múltiples clientes y lenguajes, con evolución segura.

- [ ] **Ejecución distribuida:** colas, prioridades, aislamiento por cliente, backpressure, autoescalado, cancelación, idempotencia, reintentos y recuperación. **Micro:** máquina de estados y planificación con simulación determinista; **macro:** prueba de carga abierta, fallos de nodos, mensajes duplicados y particiones; verificar límites, equidad e integridad.
- [ ] **Bibliotecas e integraciones:** API Rust, CLI, protocolo y SDKs/bindings para C ABI, Python, JavaScript/TypeScript, Java, Go y .NET; definir gestión de memoria y errores en cada contrato. **Micro:** conversión de tipos, ownership y errores; **macro:** ejecutar ejemplos y la misma matriz de fixtures en cada lenguaje y plataforma soportada, sin uso indebido de memoria.
- [ ] **Portabilidad:** Linux, Windows y macOS, arquitecturas soportadas, empaquetado y fuentes; reproducir comportamiento con recursos fijados. **Micro:** conversiones de ruta, reloj y codificación; **macro:** matriz CI nativa en cada plataforma y comparación semántica/visual aprobada.
- [ ] **Versionado y operación:** compatibilidad, migraciones, telemetría, logs, trazabilidad, dependencias y cadena de suministro. **Micro:** pruebas de contrato y snapshots de API; **macro:** actualización/rollback de versiones y reanudación de cargas con fallos inyectados, manteniendo la compatibilidad prometida.
- [ ] **Documentación y ejemplos:** satisfacer íntegramente [documentación y experiencia](documentation-experience.md), incluidas APIs y bindings de todos los lenguajes declarados. **Macro:** los pipelines construyen la documentación y ejecutan los ejemplos en entornos limpios.

**Conclusión:** la plataforma distribuida y todas las integraciones listadas cumplen pruebas y contratos, sin afirmar soporte en plataformas o versiones no validadas.
