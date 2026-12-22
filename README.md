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
| 6. Salida | Un `.md` por documento en `md/` y, aparte, un `.json` con las cifras en `json/`. |
| 7. IA (opcional) | Si se activa y hay clave configurada, revisa las líneas que parecen dañadas por el OCR y las corrige sin reescribir el resto. |

**Qué entra:**

| Entrada | Motor |
|---|---|
| PDF (con texto o escaneado) | Motor propio: capa de texto + OCR + reconstrucción documental. |
| Word (`.docx`), Excel (`.xlsx`, `.xls`), PowerPoint (`.pptx`) | [MarkItDown](https://github.com/microsoft/markitdown) en Rust (`markitdown-core`). |
| `.html`, `.epub`, `.msg` (Outlook), `.csv`, `.xml`, `.json`, `.txt` | MarkItDown en Rust. |
| `.zip` | Se descomprime y se convierte cada documento de dentro, conservando sus subcarpetas. |
| Carpeta | Se recorren todas sus subcarpetas y se conserva la misma estructura en `md/` y `json/`. La carpeta de salida no se vuelve a leer, así que se puede repetir sin duplicar nada. |

**El OCR no hay que instalarlo a mano.** Al convertir, lexmd busca Tesseract en el equipo y,
si falta, lo instala con el gestor de paquetes disponible (`winget` o el instalador oficial en
Windows, `apt`/`dnf`/`pacman`/`zypper` en Linux, `brew` en macOS). Si al Tesseract le falta el
idioma pedido, descarga `spa.traineddata` (y `osd.traineddata` para detectar páginas giradas)
a la carpeta de la app. El usuario no descarga nada por su cuenta. En la app de escritorio se
ve el estado del motor y hay un botón **Instalar ahora**; en la CLI, `lexmd ocr`.

El texto original nunca se descarta: si el OCR no se puede instalar o falla, la conversión
termina con la capa de texto del documento y lo anota en el reporte y en la tarjeta de
resultado (por ejemplo «2 página(s) sin texto reconocible (imágenes sin OCR)»).

## Instalación

### Binarios ya compilados

Cada release trae dos ejecutables por sistema: la **aplicación de escritorio** (la que se
abre con doble clic, sin ventana de consola) y la **herramienta de línea de comandos**.

| Sistema | Aplicación | Línea de comandos |
|---|---|---|
| Windows | `lexmd.exe` | `lexmd-cli.exe` |
| Linux | `lexmd-app-linux-x86_64` | `lexmd-cli-linux-x86_64` |
| macOS | `lexmd-app-macos-arm64` | `lexmd-cli-macos-arm64` |

![Ventana de lexmd](docs/captura.png)

Tesseract es opcional pero necesario para OCR:

- Windows: instalador de [Tesseract](https://github.com/UB-Mannheim/tesseract/wiki) (marcar el idioma español) y dejar `tesseract.exe` en el `PATH`.
- Debian/Ubuntu: `sudo apt install tesseract-ocr tesseract-ocr-spa`
- macOS: `brew install tesseract tesseract-lang`

### Compilar desde el código

```bash
cargo build --release   # target/release/lexmd (CLI) y target/release/lexmd-gui (app)
cargo test              # pruebas unitarias y de integración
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

### Aplicación de escritorio

Se abre con doble clic en `lexmd.exe` (Windows) o `lexmd-gui` (Linux/macOS), o desde una
terminal con `lexmd` sin argumentos.

- **Arrastra** un PDF o una carpeta de PDFs sobre la ventana, o usa **Elegir PDF…** /
  **Elegir carpeta…** (selector nativo del sistema).
- Elige el modo de OCR, el idioma y si quieres los marcadores de página.
- Pulsa **Convertir a Markdown**: la barra de progreso indica el archivo en curso y al
  terminar aparece cada `.md` generado con sus cifras y un botón para abrir la carpeta.
- También se puede abrir con la ruta ya cargada:
  `lexmd.exe "C:\libros" --convertir` (convierte al abrir).

### Línea de comandos

```bash
# un PDF -> ./lexmd/md/libro.md (y ./lexmd/json/libro.lexmd.json)
lexmd convert libro.pdf

# una carpeta entera (con sus subcarpetas) o un .zip — en paralelo, un hilo por núcleo
lexmd convert ./libros -o ./salida
lexmd convert lote.zip -o ./salida

# Word, Excel, PowerPoint, HTML, EPUB... (MarkItDown en Rust)
lexmd convert demanda.docx -o ./salida

# estado del motor OCR (lo instala si falta)
lexmd ocr --lang spa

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
| `-o, --out <dir>` | Carpeta de salida; dentro se crean `md/` y `json/` (por defecto `<carpeta del input>/lexmd`). |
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
  lib.rs       biblioteca: expone el pipeline y la interfaz
  main.rs      CLI (clap) y despacho
  bin/lexmd-gui.rs  aplicación de escritorio (sin consola en Windows)
  gui.rs       interfaz gráfica (egui/eframe)
  config.rs    opciones y rutas de salida
  extract.rs   capa de texto del PDF
  ocr.rs       imágenes del PDF, orientación y Tesseract
  ocr_setup.rs instalación automática del motor OCR y de los datos de idioma
  markitdown.rs Word, Excel, PowerPoint, HTML, EPUB, CSV… con MarkItDown en Rust
  paquete.rs   lectura de .zip (extrae sólo los documentos, sin rutas inseguras)
  markdown.rs  reconstrucción documental (funciones puras, con pruebas)
  ai.rs        verificación contextual opcional
  pipeline.rs  orquestación y paralelismo
assets/
  icon.png     icono de la app (1024 px) — generado por scripts/make_icon.py
  icon.ico     icono del .exe de Windows (16-256 px)
build.rs       incrusta icono y datos del ejecutable en Windows
scripts/
  make_icon.py      regenera el icono
  make_fixtures.py  PDFs de prueba (texto y escaneado girado)
  capture_gui.sh    captura la ventana en un X virtual (revisión de diseño)
```

## Pruebas

```bash
cargo test          # 30 unitarias + 5 de integración (PDF con texto, PDF escaneado
                    # girado, carpeta en paralelo, .zip y documento de Office)
cargo clippy -- -D warnings
```

## Limitaciones conocidas (v0.3)

- El OCR trabaja sobre las imágenes incrustadas en el PDF, no sobre un render completo de la
  página: en PDF con texto vectorial convertido a curvas y sin imagen no hay OCR posible.
- No reconoce tablas ni columnas múltiples (el texto de dos columnas puede intercalarse); en
  Word/Excel/HTML sí salen tablas, porque las resuelve MarkItDown.
- Instalar Tesseract y bajar los datos de idioma necesita red la primera vez (la app pide
  permisos de administrador por única vez en Windows y Linux).
- La verificación con IA sólo corrige ortografía evidente de OCR; no valida contenido jurídico.
- La interfaz usa OpenGL: en una máquina sin tarjeta gráfica compatible (algunas máquinas
  virtuales o servidores) la app muestra un aviso; ahí conviene la línea de comandos.

## Licencia

MIT — ver [LICENSE](LICENSE).
