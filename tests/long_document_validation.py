"""Validate the long_document example with pypdf and PDFium on Linux."""
import hashlib
import json
from pathlib import Path
import resource
import subprocess
import sys
import time

from pypdf import PdfReader
import pypdfium2 as pdfium


def main(binary, output):
    output.mkdir(parents=True, exist_ok=False)
    path = output / "book.pdf"
    with path.open("wb") as stream:
        start = time.monotonic()
        subprocess.run([binary], stdout=stream, timeout=300, check=True)
        elapsed = time.monotonic() - start
    stats = dict(seconds=elapsed, max_rss_kib=resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss,
                 sha256=hashlib.sha256(path.read_bytes()).hexdigest())
    first = PdfReader(path)
    with pdfium.PdfDocument(path) as second:
        if len(first.pages) != 2000 or len(second) != 2000:
            raise ValueError("expected 2000 pages in both readers")
        for index, page in enumerate(first.pages):
            expected = f"Record{index + 1:04}"
            other = second[index]
            try:
                text = other.get_textpage().get_text_bounded()
                width, height = other.get_size()
                if abs(width - 595.276) > 0.01 or abs(height - 419.528) > 0.01:
                    raise ValueError(f"unexpected A5 landscape dimensions at {index + 1}")
                if page.extract_text().strip() != expected or text.strip() != expected:
                    raise ValueError(f"unexpected content at {index + 1}")
            finally:
                other.close()
    stats["verified_pages"] = 2000
    (output / "report.json").write_text(json.dumps(stats, indent=2) + "\n", encoding="utf8")


if __name__ == "__main__":
    main(sys.argv[1], Path(sys.argv[2]))
