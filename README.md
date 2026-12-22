# lexmd — libros jurídicos de PDF a Markdown

Herramienta de escritorio (Rust) para convertir en lote libros y expedientes en PDF a
Markdown limpio, con **OCR** en las páginas escaneadas, **corrección de páginas giradas**
y una **verificación opcional con IA**.

Pensada para colecciones jurídicas grandes (códigos, doctrina, casaciones) que después
se usan como fuente de conocimiento para asistentes de IA: el texto queda fiel al
original, con marcadores de página para poder citar, y sin ruido de maquetación.

## Qué hace

| Paso | Qué ocurre |
|---|---|
| 1. Capa de texto | Extrae el texto real del PDF página por página (`pdf-extract`), respetando las tablas `ToUnicode` de cada fuente. |
| 2. Detección de escaneos | Si una página no trae texto útil (menos de 40 caracteres alfanuméricos) se marca para OCR. |
| 3. OCR | Toma la imagen más grande incrustada en la página, la decodifica (JPEG, PNG, FlateDecode gris/RGB/CMYK, bitonal) y la reconoce con Tesseract. |
| 4. Páginas giradas | Consulta el detector de orientación de Tesseract (`--psm 0`) y gira la imagen 90/180/270° antes de reconocerla. |
| 5. Reconstrucción | Une líneas en párrafos, recompone palabras cortadas con guion, detecta títulos (`CAPÍTULO`, `TÍTULO`, `LIBRO`, `SECCIÓN`, mayúsculas) y marca los artículos en negrita. |
| 6. Salida | Un `.md` por PDF + un `.json` con las cifras de la conversión (páginas, páginas con OCR, enderezadas, tiempo). |
| 7. IA (opcional) | Si se activa y hay clave configurada, revisa las líneas que parecen dañadas por el OCR y las corrige sin reescribir el resto. |

El texto original nunca se descarta: si el OCR falla o no está instalado, la conversión
termina con la capa de texto del PDF y lo anota en el reporte.

## Instalación

### Binario ya compilado

Descargar el ejecutable de la última release para su sistema:

- Windows: `lexmd-windows-x86_64.exe`
- Linux: `lexmd-linux-x86_64`

Tesseract es opcional pero necesario para OCR:

- Windows: instalador de [Tesseract](https://github.com/UB-Mannheim/tesseract/wiki) (marcar el idioma español) y dejar `tesseract.exe` en el `PATH`.
- Debian/Ubuntu: `sudo apt install tesseract-ocr tesseract-ocr-spa`
- macOS: `brew install tesseract tesseract-lang`

### Compilar desde el código

```bash
cargo build --release          # binario en target/release/lexmd
cargo test                     # pruebas unitarias
```

En Linux, para la interfaz gráfica hacen falta las cabeceras de X11/Wayland:

```bash
sudo apt install libx11-dev libxkbcommon-dev libwayland-dev libgl1-mesa-dev \
  libxcursor-dev libxi-dev libxrandr-dev
```

Si sólo se quiere la herramienta de línea de comandos, sin interfaz gráfica:

```bash
cargo build --release --no-default-features --features ai
```

## Uso

### Interfaz gráfica

```bash
lexmd
```

Escribir la ruta del PDF o de la carpeta, elegir el modo de OCR y pulsar **Convertir**.
La barra de progreso y el registro muestran qué archivo se está procesando.

### Línea de comandos

```bash
# un PDF -> ./markdown/libro.md
lexmd convert libro.pdf

# una carpeta entera -> ./markdown/*.md (en paralelo, un hilo por núcleo)
lexmd convert ./libros -o ./markdown

# forzar OCR en todas las páginas (libro escaneado sin capa de texto)
lexmd convert escaneado.pdf --ocr force --lang spa

# sin OCR
lexmd convert digital.pdf --ocr off

# con verificación por IA
export LEXMD_AI_URL=https://api.openai.com/v1/chat/completions
export LEXMD_AI_KEY=sk-...
lexmd convert libro.pdf --ai

# diagnóstico antes de convertir (páginas con texto vs. páginas escaneadas)
lexmd inspect libro.pdf
```

Opciones de `convert`:

| Opción | Para qué sirve |
|---|---|
| `-o, --out <dir>` | Carpeta de salida (por defecto `<carpeta del PDF>/markdown`). |
| `--ocr auto\|off\|force` | `auto` (por defecto) usa OCR sólo en páginas sin texto. |
| `--lang spa` | Idioma de Tesseract. `spa+eng` si el libro mezcla idiomas. |
| `-j, --jobs N` | Archivos en paralelo. Por defecto, núcleos disponibles. |
| `--ai` | Activa la verificación contextual (necesita las variables `LEXMD_AI_*`). |
| `--no-page-markers` | Omite los comentarios `<!-- pág. N -->`. |
| `-v, --verbose` | Muestra el detalle por archivo. |

## Formato del Markdown

```markdown
# Código Civil

<!-- pág. 12 -->

## CAPÍTULO II
DE LA CAPACIDAD

**Artículo 42.-** Toda persona tiene capacidad para ejercer sus derechos civiles
conforme a las leyes de la materia.
```

- `# Título` sale del nombre del archivo.
- `##` para `CAPÍTULO`, `TÍTULO`, `LIBRO`, `PARTE`; `###` para `SECCIÓN` y encabezados en mayúsculas.
- `**Artículo N.-**` queda en negrita al inicio de su párrafo para poder buscar por artículo.
- `<!-- pág. N -->` permite rastrear cualquier párrafo hasta la página del PDF original.

## Verificación con IA (opcional)

No hace falta IA para usar la herramienta. Si se activa, sólo se envían las líneas que
el heurístico local considera dañadas (texto espaciado letra por letra, símbolos raros,
palabras partidas), nunca el libro completo. Funciona con cualquier API compatible con
OpenAI (`POST /v1/chat/completions`) configurando `LEXMD_AI_URL`, `LEXMD_AI_KEY` y,
si se quiere otro modelo, `LEXMD_AI_MODEL` (por defecto `gpt-4o-mini`).

## Estructura del proyecto

```
src/
  main.rs      CLI (clap) y despacho
  gui.rs       interfaz gráfica (egui/eframe)
  config.rs    opciones y rutas de salida
  extract.rs   capa de texto del PDF
  ocr.rs       imágenes del PDF, orientación y Tesseract
  markdown.rs  reconstrucción documental (funciones puras, con pruebas)
  ai.rs        verificación contextual opcional
  pipeline.rs  orquestación y paralelismo
```

## Pruebas

```bash
cargo test          # pruebas unitarias (reconstrucción, rutas, OCR)
cargo clippy -- -D warnings
```

## Limitaciones conocidas (v0.1)

- El OCR trabaja sobre las imágenes incrustadas en el PDF, no sobre un render completo de la
  página: en PDF con texto vectorial convertido a curvas y sin imagen no hay OCR posible.
- No reconoce tablas ni columnas múltiples (el texto de dos columnas puede intercalarse).
- La verificación con IA sólo corrige ortografía evidente de OCR; no valida contenido jurídico.
- La GUI pide las rutas escritas a mano (todavía no tiene selector de archivos nativo).

## Licencia

MIT — ver [LICENSE](LICENSE).
