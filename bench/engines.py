"""Persistent rendering engines, one instance per worker process."""

from contextlib import contextmanager
import json
from pathlib import Path
import shlex
import shutil
import subprocess
from urllib.parse import quote, unquote, urlsplit


@contextmanager
def renderer(engine, candidate=None, chromium=None, profile=False):
    if profile and engine != "candidate":
        raise ValueError("Profile protocol is only supported by the candidate engine")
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
            browser = None
            state = None

            def open_browser():
                nonlocal browser, state
                browser = playwright.chromium.launch(executable_path=executable)
                state = {"dead": False}
                current = state
                browser.on("disconnected", lambda *_: current.update(dead=True))

            def render(path, html):
                nonlocal browser, state
                if state["dead"]:
                    render.restarts += 1
                    try:
                        browser.close()
                    except Exception:
                        pass
                    open_browser()
                current = state
                context = None
                page = None
                errors = []

                def serve(route):
                    url = urlsplit(route.request.url)
                    if url.scheme != "https" or url.netloc != "pdfbench.invalid":
                        route.abort()
                        return
                    relative = unquote(url.path).lstrip("/")
                    if relative == path.name:
                        route.fulfill(body=html, content_type="text/html; charset=utf-8")
                        return
                    asset = (path.parent / relative).resolve()
                    if asset.is_relative_to(path.parent) and asset.is_file():
                        route.fulfill(path=asset)
                    else:
                        route.fulfill(status=404)

                try:
                    # One context per document prevents cookies and storage crossing jobs.
                    context = browser.new_context(service_workers="block")
                    context.route("**/*", serve)
                    context.route_web_socket("**/*", lambda socket: socket.close())
                    page = context.new_page()
                    page.on("crash", lambda *_: current.update(dead=True))
                    page.on("pageerror", lambda error: errors.append(str(error)))
                    page.emulate_media(media="print")
                    page.goto("https://pdfbench.invalid/" + quote(path.name),
                              wait_until="load", timeout=30000)
                    page.wait_for_function("document.fonts.status === 'loaded'", timeout=30000)
                    if errors:
                        raise ValueError("JavaScript exception: " + errors[0])
                    return page.pdf(prefer_css_page_size=True, print_background=True)
                except Exception:
                    try:
                        current["dead"] |= not browser.is_connected() or (page is not None and page.is_closed())
                    except Exception:
                        current["dead"] = True
                    raise
                finally:
                    if context is not None:
                        try:
                            context.close()
                        except Exception:
                            if not current["dead"]:
                                raise

            render.restarts = 0
            open_browser()
            try:
                yield render
            finally:
                if browser is not None:
                    try:
                        browser.close()
                    except Exception:
                        if not state["dead"]:
                            raise
    elif engine == "candidate":
        process = subprocess.Popen(
            shlex.split(candidate), stdin=subprocess.PIPE, stdout=subprocess.PIPE
        )
        try:
            def render(path, html):
                request = json.dumps({"path": str(path)}).encode("utf-8") + b"\n"
                process.stdin.write(request)
                process.stdin.flush()
                header = process.stdout.readline(_MAX_PROFILE_HEADER_BYTES + 1 if profile else 128)
                if profile:
                    timings = decode_profile_header(header)
                    size = timings["pdf_bytes"]
                else:
                    if not header.endswith(b"\n") or not header.strip().isdigit():
                        raise ValueError(f"Invalid candidate response header: {header!r}")
                    size = int(header)
                if not 5 <= size <= 256 * 1024 * 1024:
                    raise ValueError(f"Invalid candidate response size: {size}")
                pdf = process.stdout.read(size)
                if len(pdf) != size:
                    raise ValueError("Candidate returned an incomplete PDF")
                return (pdf, timings) if profile else pdf

            yield render
        finally:
            try:
                process.stdin.close()
            except BrokenPipeError:
                pass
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


_MAX_PROFILE_HEADER_BYTES = 4096
_PROFILE_STAGES = frozenset(("parsing", "normalization", "styles", "layout",
                             "fragmentation", "drawing", "serialization"))
_PROFILE_COUNTERS = frozenset(("text_ns", "width_requests", "width_cache_hits", "width_shapes"))


def decode_profile_header(header):
    """Validate a bounded, versioned profile frame before reading its PDF payload."""
    if len(header) > _MAX_PROFILE_HEADER_BYTES or not header.endswith(b"\n"):
        raise ValueError("Invalid candidate profile header length or terminator")
    try:
        def unique_pairs(pairs):
            result = {}
            for key, value in pairs:
                if key in result:
                    raise ValueError("Duplicate candidate profile field")
                result[key] = value
            return result

        data = json.loads(header.decode("utf-8"), object_pairs_hook=unique_pairs)
    except (ValueError, RecursionError) as error:
        raise ValueError("Invalid candidate profile JSON") from error
    expected = _PROFILE_COUNTERS | {"protocol", "pdf_bytes", "stages_ns"}
    if not isinstance(data, dict) or set(data) != expected or data["protocol"] != "pdfbench-profile-v1":
        raise ValueError("Invalid candidate profile schema or protocol")
    stages = data["stages_ns"]
    if not isinstance(stages, dict) or set(stages) != _PROFILE_STAGES:
        raise ValueError("Invalid candidate profile stages")
    values = [data["pdf_bytes"], *(data[key] for key in _PROFILE_COUNTERS), *stages.values()]
    if any(type(value) is not int or value < 0 for value in values):
        raise ValueError("Invalid candidate profile counter")
    return data
