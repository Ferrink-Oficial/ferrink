"""Deterministic, local HTML documents and their semantic expectations."""

import base64
from dataclasses import dataclass, field
import hashlib
from html import escape
from io import BytesIO
import json
from pathlib import Path
from random import Random

from PIL import Image


@dataclass(frozen=True)
class Fixture:
    name: str
    description: str
    html: Path
    min_pages: int = 1
    max_pages: int | None = None
    required_text: tuple[str, ...] = ()
    ordered_ids: tuple[str, ...] = ()
    repeated_text: str | None = None
    page_counter: bool = True
    tags: tuple[str, ...] = field(default_factory=tuple)


CSS = """
@page { size: A4; margin: 15mm; @bottom-center {
  font: 9pt "DejaVu Sans", sans-serif;
  content: "PAG " counter(page) " / " counter(pages);
}}
* { box-sizing: border-box; }
body { font: 10pt/1.35 "DejaVu Sans", sans-serif; color: #243047; margin: 0; }
h1 { font-size: 20pt; color: #254b72; } h2 { font-size: 14pt; break-after: avoid; }
table { width: 100%; border-collapse: collapse; table-layout: fixed; }
thead { display: table-header-group; }
tr { break-inside: avoid; }
th, td { text-align: left; border-bottom: 1px solid #c1c9d4; padding: 5px; }
th { background: #e6edf6; }
.keep { break-inside: avoid; }
"""


def document(title, content, css=""):
    return (
        f'<!doctype html><html lang="pt-BR"><head><meta charset="utf-8">'
        f'<title>{escape(title)}</title><style>{CSS}{css}</style></head>'
        f'<body><h1>{escape(title)}</h1>{content}<p>FIM DOCUMENTO</p></body></html>'
    )


def table(count, prefix="ROW", varied=False):
    ids = [f"{prefix}{index:06d}" for index in range(1, count + 1)]
    rows = []
    for index, tag in enumerate(ids):
        description = "Serviço de documentação com revisão"
        if varied:
            description *= 1 + index % 3
        rows.append(
            f"<tr><td>{tag}</td><td>{escape(description)}</td><td>R$ {120 + index},00</td></tr>"
        )
    return (
        '<table><colgroup><col style="width:24%"><col><col style="width:23%"></colgroup>'
        '<thead><tr><th>REFERENCIA</th><th>Descrição</th><th>Valor</th></tr></thead>'
        f"<tbody>{''.join(rows)}</tbody></table>",
        ids,
    )


def svg():
    bars = "".join(
        f'<rect x="{i * 34 + 10}" y="{130 - height}" width="24" height="{height}" fill="#276d99"/>'
        for i, height in enumerate((39, 78, 47, 102, 88, 53, 96, 109, 73, 114, 68, 89))
    )
    return (
        '<svg width="420" height="140" viewBox="0 0 420 140" '
        'xmlns="http://www.w3.org/2000/svg">'
        '<rect width="420" height="140" fill="#e6edf6"/>'
        f'{bars}<path d="M0 130H420" stroke="#233047"/></svg>'
    )


def image_data():
    random = Random(31)
    for index in range(3):
        width, height = 900, 600
        raw = bytearray()
        for y in range(height):
            for x in range(width):
                noise = random.randrange(35)
                raw.extend(((x // 4 + noise) % 256, (y // 3 + noise) % 256, 65 + index * 55 + noise))
        image = Image.frombytes("RGB", (width, height), bytes(raw))
        buffer = BytesIO()
        image.save(buffer, format="JPEG", quality=88)
        yield base64.b64encode(buffer.getvalue()).decode("ascii")


def generate(directory, *, extended=False, real_catalog=None):
    directory.mkdir(parents=True, exist_ok=True)
    definitions = []

    def add(name, description, content, css="", **checks):
        filename = f"{name}.html"
        (directory / filename).write_text(document(description, content, css), encoding="utf-8")
        definitions.append(dict(name=name, description=description, html=filename, **checks))

    data, ids = table(12)
    add("invoice", "Fatura de serviços", '<p>CLIENTE ALFA</p>' + data,
        max_pages=1, ordered_ids=ids, required_text=["CLIENTE ALFA"], tags=["quick", "table", "invoice"])
    data, ids = table(240)
    add("table-240", "Relatório tabular", data, min_pages=5, ordered_ids=ids,
        repeated_text="REFERENCIA", tags=["quick", "table", "pagination"])
    data, ids = table(1200, varied=True)
    add("table-1200", "Extrato detalhado", data, min_pages=20, ordered_ids=ids,
        repeated_text="REFERENCIA", tags=["stress", "table", "pagination"])

    paragraph = (
        "O contrato rege a prestação dos serviços e os prazos de revisão. "
        "Cada etapa inclui o envio de evidências, a validação técnica e o registro de aprovação. "
    )
    clauses = "".join(f'<section><h2>Cláusula {i:02d}</h2><p>{paragraph * 8}</p></section>'
                      for i in range(1, 15))
    add("contract", "Contrato de prestação de serviços", clauses,
        "p { orphans: 3; widows: 3; }", min_pages=3,
        required_text=["Cláusula 01", "Cláusula 14"], tags=["quick", "text", "pagination"])
    chapters = "".join(
        f'<section class="chapter"><h2>CAPITULO {i}</h2><p>{paragraph * 6}</p></section>'
        for i in range(1, 7)
    )
    add("page-breaks", "Manual paginado", chapters,
        ".chapter + .chapter { break-before: page; }", min_pages=6, max_pages=6,
        required_text=[f"CAPITULO {i}" for i in range(1, 7)], tags=["pagination"])
    matrix = (
        '<table><thead><tr><th colspan="3">MATRIZ DE RISCOS</th></tr></thead><tbody>'
        '<tr><td rowspan="2">Categoria A</td><td>Impacto alto</td><td>ABERTO</td></tr>'
        '<tr><td>Impacto médio</td><td>RESOLVIDO</td></tr></tbody></table>'
    )
    add("table-spans", "Matriz operacional", matrix * 13,
        "table { break-inside: avoid; margin-bottom: 8mm; }", min_pages=2,
        required_text=["MATRIZ DE RISCOS", "RESOLVIDO"], tags=["table", "pagination"])
    add("columns", "Boletim editorial", f'<div class="columns"><p>{paragraph * 22}</p></div>',
        ".columns { column-count: 2; column-gap: 9mm; }", required_text=["Boletim editorial"],
        tags=["text", "columns"])
    add("svg", "Painel de indicadores", "".join(f'<section class="keep"><h2>Grafico {i}</h2>{svg()}</section>'
        for i in range(1, 7)), min_pages=2, required_text=["Grafico 6"],
        tags=["quick", "graphics"])
    pictures = "".join(
        f'<figure class="keep"><img src="data:image/jpeg;base64,{data}" alt="Amostra {index}">'
        f'<figcaption>AMOSTRA {index}</figcaption></figure>'
        for index, data in enumerate(image_data(), 1)
    )
    add("images", "Catálogo de imagens", pictures, "img { width: 128mm; }",
        min_pages=1, required_text=["AMOSTRA 1", "AMOSTRA 3"], tags=["images"])
    add("typography", "Amostras tipográficas",
        '<p>PORTUGUES ação, coração, órgão e eficiência.</p>'
        '<p><b>NEGRITO</b> <i>ITALICO</i> e <span style="font-family: DejaVu Serif">SERIF</span></p>'
        '<p dir="rtl" lang="ar">مرحبا بالعالم</p><p lang="el">Ελληνική τυπογραφία</p>'
        '<p lang="ru">Кириллический текст</p>',
        max_pages=1, required_text=["PORTUGUES", "coração", "NEGRITO", "ITALICO", "SERIF"],
        tags=["fonts", "bidi"])
    labels = "".join(
        f'<article class="keep"><b>ETIQUETA{i:06d}</b><br>Estoque local<br>Caixa {i // 5:03d}</article>'
        for i in range(1, 91)
    )
    add("labels", "Etiquetas de inventário", labels,
        "article { display:inline-block; vertical-align:top; width:32%; height:23mm;"
        " border:1px solid #bac4cf; margin:1mm .5%; padding:2mm; }",
        min_pages=2, required_text=["ETIQUETA000001", "ETIQUETA000090"], tags=["pagination", "labels"])
    if extended:
        data, ids = table(10_000, varied=True)
        add("table-10000", "Extrato de grande escala", data, min_pages=400,
            ordered_ids=ids, repeated_text="REFERENCIA", tags=["extended", "table", "pagination"])
        chapters = "".join(
            f'<section class="chapter"><h2>CHAPTER {index:03d}</h2>'
            + "".join(f'<p>Record {index:03d}-{line:02d}. {paragraph * 2}</p>'
                      for line in range(12)) + "</section>" for index in range(1, 51)
        )
        add("dense-text", "Relatório técnico extenso", chapters,
            ".chapter + .chapter { break-before: page; }", min_pages=50,
            required_text=[f"CHAPTER {index:03d}" for index in range(1, 51)],
            tags=["extended", "text", "pagination"])
        add("modern-layout", "Painel de operações",
            '<div class="grid"><div><b>SUMMARY</b><p>Regional totals</p></div>'
            '<div class="flex"><p>EAST</p><p>WEST</p></div></div>',
            ".grid { display: grid; grid-template-columns: 1fr 1fr; } .flex { display: flex; }",
            required_text=["SUMMARY", "EAST", "WEST"], tags=["extended", "layout"])
        add("mixed-scripts", "International typography",
            "<p>PORTUGUÊS: ação e eficiência.</p><p>中文 日本語 한국어 😀</p>"
            '<p dir="rtl" lang="ar">مرحبا بالعالم</p>',
            required_text=["PORTUGUÊS", "中文", "日本語", "한국어", "😀"],
            tags=["extended", "fonts", "bidi"])
        # Keep the dynamic input versioned independently of the generator.
        dynamic = Path(__file__).resolve().parent.parent / "tests/fixtures/dynamic/scripted-summary.html"
        (directory / "scripted-summary.html").write_bytes(dynamic.read_bytes())
        definitions.append(dict(name="scripted-summary", description="Script-generated summary",
                                html="scripted-summary.html", max_pages=1, page_counter=False,
                                required_text=["SCRIPTED 42"], tags=["extended", "javascript"]))
    if real_catalog is not None:
        definitions.extend(real_fixtures(real_catalog, directory))
    (directory / "manifest.json").write_text(
        json.dumps({"fixtures": definitions}, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )


def real_fixtures(catalog_path, destination):
    """Import the catalog's versioned HTML and assets with hash verification."""
    catalog_path = catalog_path.resolve(strict=True)
    source = catalog_path.parent
    output = destination / "real"
    if output.is_symlink():
        raise ValueError("Real corpus directory must not be a symlink")
    output = output.resolve()
    if not output.is_relative_to(destination.resolve()):
        raise ValueError("Real corpus directory escapes the destination")
    catalog_data = catalog_path.read_bytes()
    catalog = json.loads(catalog_data)
    templates = catalog["templates"]
    staged = {Path("catalog.json"): catalog_data}
    names = set()
    for record in templates:
        name = record.get("name")
        if not isinstance(name, str) or not name or name in names:
            raise ValueError("Real corpus template names must be nonempty and unique")
        names.add(name)
    entries = [(record, "path") for record in catalog["assets"]] + [(record, "html") for record in templates]
    for record, field in entries:
        value = record.get(field)
        if not isinstance(value, str) or not value:
            raise ValueError(f"Real corpus entry requires {field}")
        relative = Path(value)
        if relative.is_absolute() or ".." in relative.parts or relative in staged:
            raise ValueError(f"Invalid or duplicate real corpus path: {relative}")
        path = (source / relative).resolve(strict=True)
        if not path.is_relative_to(source) or not path.is_file():
            raise ValueError(f"Real corpus path escapes the catalog: {relative}")
        data = path.read_bytes()
        if hashlib.sha256(data).hexdigest() != record["sha256"]:
            raise ValueError(f"Real corpus hash mismatch: {relative}")
        staged[relative] = data
    for path in output.rglob("*"):
        if path.is_symlink() or (not path.is_dir() and path.relative_to(output) not in staged):
            raise ValueError(f"Unverified real corpus entry: {path.relative_to(output)}")
    for relative, data in staged.items():
        target = output / relative
        if not target.resolve().is_relative_to(output):
            raise ValueError(f"Real corpus output path escapes the destination: {relative}")
        target.parent.mkdir(parents=True, exist_ok=True)
        if target.exists():
            if not target.is_file() or target.read_bytes() != data:
                raise ValueError(f"Real corpus output differs: {relative}")
        else:
            with target.open("xb") as handle:
                handle.write(data)
    return [
        dict(name=f"real-{record['name']}", description=record["name"],
             html=(Path("real") / record["html"]).as_posix(),
             min_pages=record["min_pages"], max_pages=record["max_pages"],
             required_text=record["required_text"], ordered_ids=record["ordered_ids"],
             page_counter=False, tags=["real", record["category"]])
        for record in templates
    ]


def load(directory):
    directory = directory.resolve()
    manifest = json.loads((directory / "manifest.json").read_text(encoding="utf-8"))
    fixtures = []
    names = set()
    for record in manifest["fixtures"]:
        name = record["name"]
        if not name or any(char not in "abcdefghijklmnopqrstuvwxyz0123456789-_" for char in name):
            raise ValueError(f"Invalid fixture name: {name!r}")
        if name in names:
            raise ValueError(f"Duplicate fixture: {name}")
        names.add(name)
        path = (directory / record["html"]).resolve(strict=True)
        if not path.is_relative_to(directory) or not path.is_file():
            raise ValueError(f"Invalid fixture path: {path}")
        fixtures.append(Fixture(**{**record, "html": path}))
    if not fixtures:
        raise ValueError("Empty corpus")
    return fixtures
