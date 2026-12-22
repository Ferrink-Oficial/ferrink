"""Reproduce the isolated typography comparison using the frozen corpus thresholds."""
import argparse
import hashlib
import json
from pathlib import Path

import pypdfium2 as pdfium
import weasyprint

import real_document_validation as validation
from bench import corpus


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=Path("runs/typography"))
    parser.add_argument("--worker", type=Path, default=Path("target/debug/pdf-worker"))
    args = parser.parse_args()
    root = args.output.resolve()
    root.mkdir(parents=True, exist_ok=False)
    corpus.generate(root)
    validation.WORKER = str(args.worker.resolve())
    source = root / "typography.html"
    native = validation.render_native(source)
    reference = weasyprint.HTML(filename=str(source)).write_pdf()
    thresholds = json.loads(validation.THRESHOLDS_PATH.read_text(encoding="utf8"))
    for label, data in (("native", native), ("weasy", reference)):
        (root / f"{label}.pdf").write_bytes(data)
        print(label, hashlib.sha256(data).hexdigest())
        with pdfium.PdfDocument(data) as doc:
            for index in range(len(doc)):
                page = doc[index]
                bitmap = page.render(scale=thresholds["dpi"] / 72)
                bitmap.to_pil().convert("RGB").save(root / f"{label}-{index}.png")
                bitmap.close()
                page.close()
    spec = thresholds["corpus_fixtures"]["typography"]
    result = validation.validate_rendered_document("typography", native, reference, spec, thresholds)
    (root / "report.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf8")


if __name__ == "__main__":
    main()
