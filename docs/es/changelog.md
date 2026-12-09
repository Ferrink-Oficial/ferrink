# Registro de cambios

## Sin publicar

- Repite encabezados de tabla y divide filas altas del cuerpo entre líneas de texto de las celdas. Devuelve un error de funcionalidad no compatible cuando el encabezado o una línea de texto indivisible no cabe.
- Los bloques y los límites entre filas del cuerpo admiten `break-before` y `break-after` con `page`, `avoid` o `avoid-page`. Los bloques y las tablas admiten `break-inside: avoid`. También se admiten los alias antiguos `page-break-*` y un único combinador de hermanos adyacentes (`A + B`).
- La biblioteca Rust ofrece `Engine::render_profiled` para medir las etapas y el procesamiento de texto del documento. El argumento `measurement_cache` activa o desactiva, para comparar, la caché de anchos acotada a cada renderizado. Los renderizados normales usan la caché.
