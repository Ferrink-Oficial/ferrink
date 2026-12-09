"""Persistent rendering engines, one instance per worker process."""

from contextlib import contextmanager
import json
from pathlib import Path
import shlex
import shutil
import subprocess
from urllib.parse import quote, unquote, urlsplit


@contextmanager
def renderer(engine, candidate=None, chromium=None):
    if engine == "weasyprint":
        from weasyprint import HTML
        from weasyprint.text.fonts import FontConfiguration

        fonts = FontConfiguration()

        def render(path, html):
            return HTML(string=html, base_url=path.as_uri()).write_pdf(font_config=fonts)

        yield render
    elif engine == "chromium":
        from playwright.sync_api import sync_playwright

        with sync_playwright() as playwright:
            executable = ((shutil.which(chromium) or chromium) if chromium else
                          (shutil.which("chromium") or shutil.which("google-chrome")))
            browser = playwright.chromium.launch(executable_path=executable)
            try:
                page = browser.new_page()
                page.emulate_media(media="print")
                source, markup = None, ""

                def serve(route):
                    url = urlsplit(route.request.url)
                    if url.netloc != "pdfbench.invalid":
                        route.abort()
                        return
                    relative = unquote(url.path).lstrip("/")
                    if relative == source.name:
                        route.fulfill(body=markup, content_type="text/html; charset=utf-8")
                        return
                    asset = (source.parent / relative).resolve()
                    if asset.is_relative_to(source.parent) and asset.is_file():
                        route.fulfill(path=asset)
                    else:
                        route.fulfill(status=404)

                page.route("**/*", serve)

                def render(path, html):
                    nonlocal source, markup
                    source, markup = path, html
                    page.goto("https://pdfbench.invalid/" + quote(path.name), wait_until="load")
                    page.evaluate("document.fonts.ready")
                    return page.pdf(prefer_css_page_size=True, print_background=True)

                yield render
            finally:
                browser.close()
    elif engine == "candidate":
        process = subprocess.Popen(
            shlex.split(candidate), stdin=subprocess.PIPE, stdout=subprocess.PIPE
        )
        try:
            def render(path, html):
                request = json.dumps({"path": str(path)}).encode("utf-8") + b"\n"
                process.stdin.write(request)
                process.stdin.flush()
                header = process.stdout.readline(128)
                if not header.endswith(b"\n") or not header.strip().isdigit():
                    raise ValueError(f"Invalid candidate response header: {header!r}")
                size = int(header)
                if not 5 <= size <= 256 * 1024 * 1024:
                    raise ValueError(f"Invalid candidate response size: {size}")
                pdf = process.stdout.read(size)
                if len(pdf) != size:
                    raise ValueError("Candidate returned an incomplete PDF")
                return pdf

            yield render
        finally:
            process.stdin.close()
            process.stdout.close()
            try:
                process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
    else:
        raise ValueError(f"Unknown engine: {engine}")


def read_html(path):
    return Path(path).read_text(encoding="utf-8")


def check_pdf(pdf):
    if not pdf.startswith(b"%PDF-") or not pdf.rstrip().endswith(b"%%EOF"):
        raise ValueError("Engine response is not a complete PDF")
