"""Independent real-document fidelity and navigation gate:
python tests/real_document_validation.py [--output report.json].

Validates all corpus fixtures (`images`, `svg`, `contract`, `page-breaks`, `table-spans`,
`columns`, `labels`, `typography_ltr`) and the versioned real-document catalog (`tests/corpus/real/`)
through `target/release/pdf-worker --native` against WeasyPrint 70.0 using frozen thresholds in
`tests/real_document_thresholds.json`, two independent PDF readers (`pypdf` + `pypdfium2`), plus negative
security, link, SVG, image, and web-compatibility bidi-strict rejection checks.
"""
import argparse
from collections import Counter
import hashlib
import io
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unicodedata

from PIL import Image, ImageChops
from pypdf import PdfReader
import pypdfium2 as pdfium
import weasyprint

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from bench import corpus

WORKER = str(ROOT / "target/release/pdf-worker")
THRESHOLDS_PATH = ROOT / "tests/real_document_thresholds.json"


def normalize_text(text: str) -> str:
    return " ".join(unicodedata.normalize("NFKC", text).split())


def render_native(html_path: Path, asset_dir: Path | None = None) -> bytes:
    cmd = [WORKER, "--native"]
    if asset_dir is not None:
        cmd.extend(["--allow-asset-dir", str(asset_dir)])
    proc = subprocess.run(
        cmd,
        input=(json.dumps({"path": str(html_path.resolve())}) + "\n").encode(),
        capture_output=True,
    )
    if proc.returncode != 0:
        raise RuntimeError(proc.stderr.decode("utf-8", errors="replace").strip())
    size_line, pdf_bytes = proc.stdout.split(b"\n", 1)
    assert int(size_line) == len(pdf_bytes), "worker length header mismatch"
    return pdf_bytes


def verify_embedded_fonts(reader: PdfReader) -> int:
    font_count = 0
    for page in reader.pages:
        resources = page.get("/Resources") or {}
        fonts = resources.get("/Font") or {}
        for _, font_ref in fonts.items():
            font_obj = font_ref.get_object()
            assert font_obj.get("/Subtype") == "/Type0", f"expected Type0, got {font_obj.get('/Subtype')}"
            assert "/ToUnicode" in font_obj, "missing /ToUnicode"
            desc = font_obj.get("/DescendantFonts")[0].get_object()
            descriptor = desc.get("/FontDescriptor").get_object()
            assert "/FontFile2" in descriptor, "missing /FontFile2"
            font_count += 1
    return font_count


def raster_diff_fraction(img_a: Image.Image, img_b: Image.Image, delta: int) -> float:
    size = max(img_a.width, img_b.width), max(img_a.height, img_b.height)
    ca = Image.new("RGB", size, "white")
    cb = Image.new("RGB", size, "white")
    ca.paste(img_a.convert("RGB"), (0, 0))
    cb.paste(img_b.convert("RGB"), (0, 0))
    r, g, b = ImageChops.difference(ca, cb).split()
    peak = ImageChops.lighter(ImageChops.lighter(r, g), b)
    return sum(peak.histogram()[delta + 1 :]) / (peak.width * peak.height)


def count_outline_items(outline_list) -> int:
    total = 0
    for item in outline_list or []:
        if isinstance(item, list):
            total += count_outline_items(item)
        else:
            total += 1
    return total


def inspect_pdf_features(reader: PdfReader) -> dict:
    images = []
    smasks = 0
    uri_links = []
    internal_links = 0
    has_vector_path = False
    has_vector_clip = False
    has_shading = False

    for page in reader.pages:
        res = page.get("/Resources") or {}
        xobj = res.get("/XObject") or {}
        for _, v in xobj.items():
            o = v.get_object()
            if o.get("/Subtype") == "/Image":
                has_smask = "/SMask" in o
                if has_smask:
                    smasks += 1
                images.append(
                    {
                        "width": int(o.get("/Width", 0)),
                        "height": int(o.get("/Height", 0)),
                        "smask": has_smask,
                    }
                )
        for annot in page.get("/Annots") or []:
            ao = annot.get_object()
            act = ao.get("/A")
            if act:
                acto = act.get_object()
                if "/URI" in acto:
                    uri_links.append(str(acto["/URI"]))
            if "/Dest" in ao:
                internal_links += 1

        contents = page.get_contents()
        if contents is not None:
            raw = contents.get_data()
            if re.search(rb"\bm\n", raw) and re.search(rb"(?:^|\s)(?:f|f\*|S|B|B\*)\n", raw):
                has_vector_path = True
            if re.search(rb"W\*? n\n", raw):
                has_vector_clip = True
            if re.search(rb"\bsh\n", raw):
                has_shading = True

    info = {str(k): str(v) for k, v in (reader.metadata or {}).items()}
    return {
        "images": images,
        "smasks": smasks,
        "uri_links": uri_links,
        "internal_links": internal_links,
        "outlines": count_outline_items(getattr(reader, "outline", [])),
        "info": info,
        "has_vector_path": has_vector_path,
        "has_vector_clip": has_vector_clip,
        "has_shading": has_shading,
    }


def validate_rendered_document(
    name: str,
    native_pdf: bytes,
    weasy_pdf: bytes,
    spec: dict,
    global_thresholds: dict,
    *,
    ordered_ids: list[str] | None = None,
    expected_external_links: list[str] | None = None,
    expected_metadata: dict | None = None,
) -> dict:
    reader = PdfReader(io.BytesIO(native_pdf), strict=True)
    expected_pages = spec["pages"]
    assert len(reader.pages) == expected_pages, (
        f"{name}: expected {expected_pages} pages, got {len(reader.pages)}"
    )
    box = reader.pages[0].mediabox
    size_spec = global_thresholds["page_size_pt"]
    assert abs(float(box.width) - size_spec["width"]) <= size_spec["tolerance"], (
        f"{name}: unexpected page width {float(box.width)}"
    )
    assert abs(float(box.height) - size_spec["height"]) <= size_spec["tolerance"], (
        f"{name}: unexpected page height {float(box.height)}"
    )
    embedded_fonts = verify_embedded_fonts(reader)
    assert embedded_fonts > 0, f"{name}: no embedded fonts"

    ndoc = pdfium.PdfDocument(native_pdf)
    wdoc = pdfium.PdfDocument(weasy_pdf)
    assert len(ndoc) == expected_pages and len(wdoc) == expected_pages, (
        f"{name}: pdfium page count mismatch native={len(ndoc)} weasy={len(wdoc)}"
    )

    pypdf_text = normalize_text(" ".join((p.extract_text() or "") for p in reader.pages))
    pdfium_text = normalize_text(
        " ".join(ndoc[i].get_textpage().get_text_bounded() for i in range(len(ndoc)))
    )
    weasy_text = normalize_text(
        " ".join(wdoc[i].get_textpage().get_text_bounded() for i in range(len(wdoc)))
    )

    for req in spec.get("required_text", []):
        norm = normalize_text(req)
        assert norm in pypdf_text, f"{name}: pypdf missing required text {norm!r}"
        assert norm in pdfium_text, f"{name}: pdfium missing required text {norm!r}"

    if ordered_ids:
        id_set = set(ordered_ids)
        assert [w for w in pypdf_text.split() if w in id_set] == ordered_ids, (
            f"{name}: pypdf ordered IDs mismatch"
        )
        assert [w for w in pdfium_text.split() if w in id_set] == ordered_ids, (
            f"{name}: pdfium ordered IDs mismatch"
        )

    nwords = Counter(pdfium_text.split())
    wwords = Counter(weasy_text.split())
    inter = sum((nwords & wwords).values())
    union = sum((nwords | wwords).values())
    word_ratio = inter / union if union else 1.0
    assert word_ratio >= spec["min_matched_word_ratio"], (
        f"{name}: word ratio {word_ratio:.4f} < {spec['min_matched_word_ratio']}"
    )

    dpi = global_thresholds["dpi"]
    delta = global_thresholds["pixel_delta"]
    scale = dpi / 72.0
    page_diffs = []
    for i in range(expected_pages):
        n_img = ndoc[i].render(scale=scale).to_pil().convert("RGB")
        w_img = wdoc[i].render(scale=scale).to_pil().convert("RGB")
        diff = raster_diff_fraction(w_img, n_img, delta)
        page_diffs.append(round(diff, 6))
        assert diff <= spec["max_page_visual_diff"], (
            f"{name}: page {i + 1} visual diff {diff:.5f} > {spec['max_page_visual_diff']}"
        )

    feats = inspect_pdf_features(reader)
    assert len(feats["images"]) >= spec.get("min_images", 0), (
        f"{name}: expected >= {spec.get('min_images', 0)} images, got {len(feats['images'])}"
    )
    if spec.get("require_no_raster_images"):
        assert len(feats["images"]) == 0, (
            f"{name}: expected vector-only PDF without image XObjects, got {len(feats['images'])}"
        )
    assert feats["smasks"] >= spec.get("min_smasks", 0), (
        f"{name}: expected >= {spec.get('min_smasks', 0)} /SMask objects, got {feats['smasks']}"
    )
    if spec.get("expect_vector_svg"):
        assert feats["has_vector_path"] and feats["has_vector_clip"], (
            f"{name}: expected SVG vector path and clip operators in PDF stream"
        )
    assert len(feats["uri_links"]) >= spec.get("min_uri_links", 0), (
        f"{name}: expected >= {spec.get('min_uri_links', 0)} URI links, got {feats['uri_links']}"
    )
    for uri in expected_external_links or []:
        assert uri in feats["uri_links"], f"{name}: missing URI annotation {uri!r}"
    assert feats["internal_links"] >= spec.get("min_internal_links", 0), (
        f"{name}: expected >= {spec.get('min_internal_links', 0)} internal /Dest links, got {feats['internal_links']}"
    )
    assert feats["outlines"] >= spec.get("min_outlines", 0), (
        f"{name}: expected >= {spec.get('min_outlines', 0)} outline items, got {feats['outlines']}"
    )
    for meta_key, expected_val in (expected_metadata or {}).items():
        actual = feats["info"].get(meta_key, "")
        assert expected_val in actual, (
            f"{name}: metadata {meta_key} {actual!r} missing {expected_val!r}"
        )

    return {
        "pages": len(reader.pages),
        "embedded_font_refs": embedded_fonts,
        "matched_word_ratio": round(word_ratio, 6),
        "page_visual_diffs": page_diffs,
        "max_page_visual_diff": max(page_diffs),
        "images": len(feats["images"]),
        "smasks": feats["smasks"],
        "uri_links": len(feats["uri_links"]),
        "internal_links": feats["internal_links"],
        "outlines": feats["outlines"],
    }


def verify_catalog_integrity(catalog_path: Path, thresholds: dict) -> dict:
    actual_cat_sha = hashlib.sha256(catalog_path.read_bytes()).hexdigest()
    assert actual_cat_sha == thresholds["catalog_sha256"], (
        f"catalog hash mismatch: {actual_cat_sha} != {thresholds['catalog_sha256']}"
    )
    catalog = json.loads(catalog_path.read_text(encoding="utf-8"))
    assert catalog["font_manifest_sha256"] == thresholds["font_manifest_sha256"]
    catalog_dir = catalog_path.parent.resolve()
    for group_key in ("assets", "templates"):
        for item in catalog[group_key]:
            rel = item["html"] if group_key == "templates" else item["path"]
            resolved = (catalog_dir / rel).resolve(strict=True)
            assert resolved.is_relative_to(catalog_dir) and resolved.is_file()
            digest = hashlib.sha256(resolved.read_bytes()).hexdigest()
            assert digest == item["sha256"], f"hash mismatch for {rel}: {digest} != {item['sha256']}"
    return catalog


def run_negative_checks(cdir: Path, bl_pdf: bytes, bl_weasy: bytes, spec: dict, thresholds: dict) -> list[str]:
    caught = []

    # 1. Invalid HTML dir attribute must fail closed in Strict mode.
    with tempfile.TemporaryDirectory() as tmp:
        bad_dir = Path(tmp) / "invalid-dir.html"
        bad_dir.write_text('<p dir="bogus">Invalid dir</p>', encoding="utf-8")
        try:
            render_native(bad_dir)
        except RuntimeError as err:
            assert "bidi-dir-invalid" in str(err) or 'dir="bogus"' in str(err), str(err)
            caught.append("strict_invalid_dir_rejection")
        else:
            raise AssertionError('invalid dir="bogus" unexpectedly succeeded')

    # 2. Default DenyAllResolver denies business-letter.html local asset resolution.
    real_dir = (ROOT / "tests/corpus/real").resolve()
    try:
        render_native(real_dir / "business-letter.html", asset_dir=None)
    except RuntimeError as err:
        assert "denied" in str(err).lower() or "resource" in str(err).lower(), str(err)
        caught.append("default_deny_all_blocks_local_assets")
    else:
        raise AssertionError("business-letter.html unexpectedly rendered without --allow-asset-dir")

    # 3. Path traversal outside --allow-asset-dir is denied.
    with tempfile.TemporaryDirectory() as tmp:
        td = Path(tmp)
        sub = td / "safe"
        sub.mkdir()
        (td / "secret.png").write_bytes((real_dir / "assets/logo-alpha.png").read_bytes())
        html = sub / "traversal.html"
        html.write_text('<!doctype html><html><body><img src="../secret.png"></body></html>', encoding="utf-8")
        try:
            render_native(html, asset_dir=sub)
        except RuntimeError:
            caught.append("path_traversal_denied")
        else:
            raise AssertionError("path traversal outside --allow-asset-dir unexpectedly succeeded")

        # 4. Broken internal link rejected in Strict mode.
        broken = sub / "broken_link.html"
        broken.write_text('<!doctype html><html><body><a href="#missing">jump</a></body></html>', encoding="utf-8")
        try:
            render_native(broken)
        except RuntimeError:
            caught.append("broken_internal_link_rejected")
        else:
            raise AssertionError("broken #missing link unexpectedly succeeded")

        # 5. Disallowed link scheme rejected in Strict mode.
        js_link = sub / "js_link.html"
        js_link.write_text('<!doctype html><html><body><a href="javascript:alert(1)">xss</a></body></html>', encoding="utf-8")
        try:
            render_native(js_link)
        except RuntimeError:
            caught.append("disallowed_link_scheme_rejected")
        else:
            raise AssertionError("javascript: link unexpectedly succeeded")

        # 6. Corrupt PNG payload rejected.
        bad_img = sub / "bad_img.html"
        bad_img.write_text('<!doctype html><html><body><img src="data:image/png;base64,bm90LXBuZw=="></body></html>', encoding="utf-8")
        try:
            render_native(bad_img)
        except RuntimeError:
            caught.append("corrupt_png_rejected")
        else:
            raise AssertionError("corrupt PNG data URI unexpectedly succeeded")

    # 7. Gate itself catches a mutated missing-text regression.
    mut_spec = dict(spec)
    mut_spec["required_text"] = ["NON_EXISTENT_SENTINEL"]
    try:
        validate_rendered_document("mutated_negative", bl_pdf, bl_weasy, mut_spec, thresholds)
    except AssertionError:
        caught.append("validator_catches_missing_text")
    else:
        raise AssertionError("validator failed to detect missing sentinel text")

    return caught


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, help="Optional JSON report path")
    args = parser.parse_args()

    thresholds = json.loads(THRESHOLDS_PATH.read_text(encoding="utf-8"))
    manifest_sha = hashlib.sha256((ROOT / thresholds["font_manifest_path"]).read_bytes()).hexdigest()
    assert manifest_sha == thresholds["font_manifest_sha256"], "font manifest hash mismatch"

    catalog = verify_catalog_integrity(ROOT / thresholds["catalog_path"], thresholds)

    report = {
        "version": thresholds["version"],
        "font_manifest_sha256": manifest_sha,
        "catalog_sha256": thresholds["catalog_sha256"],
        "corpus_fixtures": {},
        "real_templates": {},
    }

    with tempfile.TemporaryDirectory() as tmp:
        cdir = Path(tmp) / "corpus"
        corpus.generate(cdir)

        for name, spec in thresholds["corpus_fixtures"].items():
            if name == "typography_ltr":
                raw = (cdir / "typography.html").read_text(encoding="utf-8")
                ltr = re.sub(r'<p dir="rtl"[^>]*>.*?</p>', "", raw)
                html_path = cdir / "typography_ltr.html"
                html_path.write_text(ltr, encoding="utf-8")
            else:
                html_path = cdir / f"{name}.html"
            npdf = render_native(html_path)
            wpdf = weasyprint.HTML(filename=str(html_path)).write_pdf()
            report["corpus_fixtures"][name] = validate_rendered_document(
                name, npdf, wpdf, spec, thresholds
            )

        real_dir = (ROOT / "tests/corpus/real").resolve()
        templates = {t["name"]: t for t in catalog["templates"]}
        bl_pair = None
        for name, spec in thresholds["real_templates"].items():
            tmeta = templates[name]
            html_path = real_dir / tmeta["html"]
            merged_spec = {**spec, "required_text": tmeta["required_text"]}
            npdf = render_native(html_path, asset_dir=real_dir)
            wpdf = weasyprint.HTML(filename=str(html_path)).write_pdf()
            if name == "business-letter":
                bl_pair = (npdf, wpdf, merged_spec)
            report["real_templates"][name] = validate_rendered_document(
                f"real/{name}",
                npdf,
                wpdf,
                merged_spec,
                thresholds,
                ordered_ids=tmeta.get("ordered_ids"),
                expected_external_links=tmeta.get("expected_external_links"),
                expected_metadata=tmeta.get("expected_metadata"),
            )

        report["negative_checks_caught"] = run_negative_checks(
            cdir, bl_pair[0], bl_pair[1], bl_pair[2], thresholds
        )

    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")

    print(
        f"Real-document validation OK: {len(report['corpus_fixtures'])} corpus fixtures, "
        f"{len(report['real_templates'])} real templates, "
        f"{len(report['negative_checks_caught'])} negative checks caught"
    )


if __name__ == "__main__":
    main()
