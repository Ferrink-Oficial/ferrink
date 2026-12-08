"""Independent M1 validation gate: python tests/native_pdf_validation.py [--output report.json].

Requires pypdf==7.3.1, pypdfium2==5.15.2, Pillow==13.0.0; build release pdf-worker first.
Automatically runs Poppler pdftotext as a third check when installed on PATH.
"""
import argparse
import hashlib
import io
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import unicodedata

from PIL import Image
import pypdf
from pypdf import PdfReader
from pypdf.errors import PdfReadError
import pypdfium2 as pdfium
from pypdfium2._helpers.misc import PdfiumError


ROOT = Path(__file__).resolve().parents[1]
WORKER = str(ROOT / "target/release/pdf-worker")
FONT_MANIFEST = ROOT / "assets/fonts/MANIFEST.json"


def normalize_text(text: str) -> str:
    return " ".join(unicodedata.normalize("NFKC", text).split())


def render_single(html_path: Path) -> bytes:
    out = subprocess.check_output(
        [WORKER, "--native"],
        input=(json.dumps({"path": str(html_path)}) + "\n").encode(),
    )
    size_line, pdf_bytes = out.split(b"\n", 1)
    assert int(size_line) == len(pdf_bytes), "worker length header mismatch"
    return pdf_bytes


def verify_embedded_fonts(reader: PdfReader) -> int:
    font_count = 0
    for page in reader.pages:
        resources = page.get("/Resources") or {}
        fonts = resources.get("/Font") or {}
        for _, font_ref in fonts.items():
            font_obj = font_ref.get_object()
            assert font_obj.get("/Subtype") == "/Type0", f"expected Type0 font, got {font_obj.get('/Subtype')}"
            assert "/ToUnicode" in font_obj, "missing /ToUnicode CMap"
            descendants = font_obj.get("/DescendantFonts")
            assert descendants and len(descendants) == 1
            cid_font = descendants[0].get_object()
            descriptor = cid_font.get("/FontDescriptor").get_object()
            assert "/FontFile2" in descriptor, "missing embedded /FontFile2 stream"
            font_count += 1
    return font_count


def raster_margin_and_ink_check(
    doc: pdfium.PdfDocument,
    expect_ink: bool,
    check_margins: bool = True,
) -> dict:
    dpi = 150
    scale = dpi / 72.0
    margin_guard_px = int(38.0 * scale)  # 42pt margins -> 4pt guard inside border
    stats = []
    for idx in range(len(doc)):
        page = doc[idx]
        bitmap = page.render(scale=scale)
        img: Image.Image = bitmap.to_pil().convert("RGB")
        w, h = img.size
        pixels = img.get_flattened_data() if hasattr(img, "get_flattened_data") else img.getdata()
        non_white = 0
        overflow = 0
        for p_idx, (r, g, b) in enumerate(pixels):
            if r < 250 or g < 250 or b < 250:
                non_white += 1
                if check_margins:
                    x = p_idx % w
                    y = p_idx // w
                    if (
                        x < margin_guard_px
                        or x >= w - margin_guard_px
                        or y < margin_guard_px
                        or y >= h - margin_guard_px
                    ):
                        overflow += 1
        if expect_ink:
            assert non_white > 0, f"page {idx + 1} rendered completely blank"
        else:
            assert non_white == 0, f"empty page {idx + 1} unexpectedly had {non_white} dark pixels"
        assert overflow == 0, f"page {idx + 1} had {overflow} ink pixels outside safe margin bounds"
        stats.append({"page": idx + 1, "width_px": w, "height_px": h, "ink_pixels": non_white, "margin_overflow_px": overflow})
    return {"pages": stats}


def validate_with_both_readers(
    name: str,
    html: str,
    directory: Path,
    *,
    required_substrings: list[str] | None = None,
    required_tokens: list[str] | None = None,
    min_pages: int = 1,
    max_pages: int | None = None,
    expect_ink: bool = True,
    check_margins: bool = True,
    expected_title: str | None = None,
) -> dict:
    path = directory / f"{name}.html"
    path.write_text(html, encoding="utf-8")
    pdf_bytes = render_single(path)

    # Reader 1: pypdf strict=True
    reader = PdfReader(io.BytesIO(pdf_bytes), strict=True)
    assert len(reader.pages) >= min_pages, f"{name}: pypdf pages {len(reader.pages)} < {min_pages}"
    if max_pages is not None:
        assert len(reader.pages) <= max_pages, f"{name}: pypdf pages {len(reader.pages)} > {max_pages}"
    for page in reader.pages:
        box = page.mediabox
        assert abs(float(box.width) - 595.0) < 1.0
        assert abs(float(box.height) - 842.0) < 1.0
    if expected_title is not None:
        assert reader.metadata and reader.metadata.get("/Title") == expected_title
    embedded_fonts = verify_embedded_fonts(reader)
    if expect_ink:
        assert embedded_fonts > 0, f"{name}: no embedded fonts found"
    pypdf_text = normalize_text(" ".join(p.extract_text() or "" for p in reader.pages))

    # Reader 2: Google PDFium (pypdfium2)
    doc = pdfium.PdfDocument(pdf_bytes)
    assert len(doc) == len(reader.pages), f"{name}: page count mismatch pypdf={len(reader.pages)} pdfium={len(doc)}"
    pdfium_pages_text = []
    for idx in range(len(doc)):
        tp = doc[idx].get_textpage()
        pdfium_pages_text.append(tp.get_text_bounded())
    pdfium_text = normalize_text(" ".join(pdfium_pages_text))

    for needle in required_substrings or []:
        norm_needle = normalize_text(needle)
        assert norm_needle in pypdf_text, f"{name}: pypdf missing {norm_needle!r}"
        assert norm_needle in pdfium_text, f"{name}: pdfium missing {norm_needle!r}"
        found = any(doc[i].get_textpage().search(norm_needle).get_next() is not None for i in range(len(doc)))
        assert found, f"{name}: pdfium search failed for {norm_needle!r}"

    if required_tokens is not None:
        token_set = set(required_tokens)
        pypdf_found = [w for w in pypdf_text.split() if w in token_set]
        pdfium_found = [w for w in pdfium_text.split() if w in token_set]
        assert pypdf_found == required_tokens, f"{name}: pypdf token mismatch ({len(pypdf_found)}/{len(required_tokens)})"
        assert pdfium_found == required_tokens, f"{name}: pdfium token mismatch ({len(pdfium_found)}/{len(required_tokens)})"

    raster_info = raster_margin_and_ink_check(doc, expect_ink=expect_ink, check_margins=check_margins)

    # Optional Reader 3: Poppler pdftotext when available
    poppler_checked = False
    if shutil.which("pdftotext"):
        pdf_tmp = directory / f"{name}.pdf"
        pdf_tmp.write_bytes(pdf_bytes)
        poppler_out = subprocess.check_output(["pdftotext", str(pdf_tmp), "-"], text=True, encoding="utf-8")
        poppler_norm = normalize_text(poppler_out)
        for needle in required_substrings or []:
            assert normalize_text(needle) in poppler_norm, (
                f"{name}: poppler missing {needle!r} in {poppler_norm!r}"
            )
        poppler_checked = True

    return {
        "fixture": name,
        "html_sha256": hashlib.sha256(html.encode("utf-8")).hexdigest(),
        "pdf_bytes": len(pdf_bytes),
        "pdf_sha256": hashlib.sha256(pdf_bytes).hexdigest(),
        "pages": len(reader.pages),
        "embedded_font_refs": embedded_fonts,
        "poppler_checked": poppler_checked,
        "raster": raster_info,
    }


def check_negative_readers_and_rejections(directory: Path, sample_pdf: bytes) -> dict:
    # Negative check of the readers themselves: truncated and corrupted PDFs must fail.
    for label, bad_pdf in [
        ("truncated", sample_pdf[: len(sample_pdf) // 2]),
        ("corrupted", b"%PDF-1.7\n1 0 obj\n<< /Bad >>\nendobj\n%%EOF\n"),
    ]:
        try:
            PdfReader(io.BytesIO(bad_pdf), strict=True)
            raise AssertionError(f"pypdf unexpectedly accepted {label} PDF")
        except PdfReadError:
            pass
        try:
            pdfium.PdfDocument(bad_pdf)
            raise AssertionError(f"pypdfium2 unexpectedly accepted {label} PDF")
        except PdfiumError:
            pass

    # Strict-mode worker rejections
    rejected = []
    for name, bad_html in [
        ("nul.html", "<p>a\x00b</p>"),
        ("ctrl.html", "<p>a\x01b</p>"),
        ("non_bidi_rtl.html", "<p>مرحبا</p>"),
        ("table_unsupported.html", "<table><tr><td>cell</td></tr></table>"),
        ("script_unsupported.html", "<script>alert(1)</script><p>x</p>"),
        ("external_img.html", '<img src="/etc/passwd">'),
        ("css_grid.html", "<style>p { display: grid; }</style><p>x</p>"),
        ("css_unapplied_flex.html", "<style>.unused { display: flex; }</style><p>x</p>"),
    ]:
        p = directory / name
        p.write_text(bad_html, encoding="utf-8")
        res = subprocess.run(
            [WORKER, "--native"],
            input=(json.dumps({"path": str(p)}) + "\n").encode(),
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        assert res.returncode != 0, f"worker unexpectedly accepted {name}"
        rejected.append(name)

    return {"negative_pdf_checks": ["truncated", "corrupted"], "worker_rejections": rejected}


def check_persistent_isolation_and_determinism(directory: Path) -> dict:
    doc_a = directory / "iso_a.html"
    doc_b = directory / "iso_b.html"
    doc_a.write_text(
        "<html lang='pt-BR'><head><title>Job A</title></head><body><p>Ação determinística.</p></body></html>",
        encoding="utf-8",
    )
    doc_b.write_text(
        "<html lang='es'><head><title>Job B</title></head><body><p style='font-family: \"DejaVu Serif\"'>ISOLATION_SECRET_B</p></body></html>",
        encoding="utf-8",
    )
    proc = subprocess.Popen(
        [WORKER, "--native"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    assert proc.stdin and proc.stdout

    def send_and_read(path: Path) -> bytes:
        proc.stdin.write((json.dumps({"path": str(path)}) + "\n").encode())
        proc.stdin.flush()
        header = proc.stdout.readline()
        size = int(header.strip())
        payload = proc.stdout.read(size)
        assert len(payload) == size
        return payload

    pdf_a1 = send_and_read(doc_a)
    pdf_b = send_and_read(doc_b)
    pdf_a2 = send_and_read(doc_a)
    proc.stdin.close()
    rc = proc.wait(timeout=10)
    assert rc == 0, f"persistent worker exited with {rc}"
    assert pdf_a1 == pdf_a2, "repeated document in persistent session differed"
    assert pdf_a1 != pdf_b
    text_a2 = PdfReader(io.BytesIO(pdf_a2), strict=True).pages[0].extract_text()
    assert "ISOLATION_SECRET_B" not in text_a2
    return {"persistent_session_determinism": True, "a_sha256": hashlib.sha256(pdf_a1).hexdigest()}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, help="Optional JSON report path")
    args = parser.parse_args()

    manifest = json.loads(FONT_MANIFEST.read_text(encoding="utf-8"))
    results = []

    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp)

        results.append(
            validate_with_both_readers(
                "multilingual_shaping",
                """<!doctype html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<title>Relatório (Ação &amp; Coração)</title>
<style>
  body { font-family: "DejaVu Sans", sans-serif; font-size: 10.5pt; line-height: 1.4; }
  h1 { text-align: center; color: #102030; }
  .serif { font-family: "DejaVu Serif", serif; }
  .mono { font-family: "DejaVu Sans Mono", monospace; white-space: pre; }
  .ignored { unknown-prop: 99px; font-weight: banana; }
</style>
</head>
<body>
  <h1>Ação, Coração &amp; São Paulo</h1>
  <p>Português: não, é, ê, ô, ü, à, ç. Español: ¿¡ñáéíóú!</p>
  <p>Ligatures: office, fluent, diff. Combining: cafe\u0301 vs café vs q\u0301.</p>
  <p class="serif"><strong>Bold</strong> <em>Italic</em> Greek: Ελληνικά. Cyrillic: Привет мир.</p>
  <p class="mono">line 1\n  line 2</p>
</body>
</html>""",
                directory,
                required_substrings=[
                    "Ação, Coração & São Paulo",
                    "Português: não, é, ê, ô, ü, à, ç.",
                    "Español: ¿¡ñáéíóú!",
                    "office, fluent, diff.",
                    "café vs café vs q́.",
                    "Ελληνικά.",
                    "Привет мир.",
                ],
                expected_title="Relatório (Ação & Coração)",
            )
        )

        tokens = [f"ITEM{i:04d}" for i in range(700)]
        results.append(
            validate_with_both_readers(
                "paginated_tokens_and_wrapping",
                (
                    "<p>ação WWW iii</p>"
                    f"<p>{'W' * 110}</p>"
                    f"<p>{'i' * 110}</p>"
                    f"<p>{'ç' * 220}</p>"
                    "<p>escape (teste)\\ fim</p>"
                    f"<p>{' '.join(tokens)}</p>"
                ),
                directory,
                required_substrings=["ação WWW iii", "escape (teste)\\ fim"],
                required_tokens=tokens,
                min_pages=2,
            )
        )

        results.append(
            validate_with_both_readers(
                "empty_document",
                "<!doctype html><html><body></body></html>",
                directory,
                min_pages=1,
                max_pages=1,
                expect_ink=False,
                check_margins=False,
            )
        )

        sample_pdf = render_single(directory / "multilingual_shaping.html")
        negatives = check_negative_readers_and_rejections(directory, sample_pdf)
        isolation = check_persistent_isolation_and_determinism(directory)

    report = {
        "readers": {
            "pypdf": pypdf.__version__,
            "pypdfium2": str(pdfium.version.PYPDFIUM_INFO),
            "poppler_pdftotext": bool(shutil.which("pdftotext")),
        },
        "font_manifest_sha256": hashlib.sha256(FONT_MANIFEST.read_bytes()).hexdigest(),
        "bundled_fonts": len(manifest["fonts"]),
        "fixtures": results,
        "negatives": negatives,
        "isolation": isolation,
    }
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")

    print(
        f"pypdf {pypdf.__version__} + pypdfium2 {pdfium.version.PYPDFIUM_INFO}: "
        f"{len(results)} fixtures, {len(negatives['worker_rejections'])} worker rejections, "
        f"2 negative reader checks, persistent isolation OK"
    )


if __name__ == "__main__":
    main()
