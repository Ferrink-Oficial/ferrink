"""Persistent WeasyPrint reference for testing the external worker protocol."""

import json
from pathlib import Path
import sys

from .engines import check_pdf, read_html, renderer


def main():
    output = sys.stdout.buffer
    with renderer("weasyprint") as render:
        for line in sys.stdin:
            path = Path(json.loads(line)["path"])
            if not path.is_absolute():
                raise ValueError("source path must be absolute")
            pdf = render(path, read_html(path))
            check_pdf(pdf)
            output.write(f"{len(pdf)}\n".encode("ascii"))
            output.write(pdf)
            output.flush()


if __name__ == "__main__":
    main()
