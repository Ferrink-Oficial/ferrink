"""Post-run structural and corpus-semantic audit of benchmark attempts.

This audit must be called after timing has stopped. It does not establish
visual fidelity or approve an engine for the performance comparison gate.
"""

from pathlib import Path

from pypdf import PdfReader
import pypdfium2 as pdfium

from .fidelity import Page, normalize, semantic_errors
from .pdf_size import stored_pdf_bytes


def pdfium_pages(artifact):
    pages = []
    with pdfium.PdfDocument(str(artifact)) as document:
        for page in document:
            try:
                text = page.get_textpage()
                try:
                    pages.append(Page(tuple(map(float, page.get_size())),
                                      normalize(text.get_text_range()), {}))
                finally:
                    text.close()
            finally:
                page.close()
    return pages


def audit_result(result, fixtures):
    """Audit every recorded attempt, including failures, and retain its outcome."""
    sources = {str(fixture.html): fixture for fixture in fixtures}
    audited = valid = 0
    for job in result["jobs"]:
        job.pop("pdf_size_breakdown", None)
        if job.get("attempt", 1) == 0:
            job.pop("audit_errors", None)
            job["audit_status"] = "not_attempted"
            continue
        audited += 1
        errors = []
        if job.get("error") is not None:
            errors.append(f"Render failed: {job['error']}")
        else:
            try:
                fixture = sources[job["source"]]
                artifact = Path(job["artifact"])
                pdf = PdfReader(artifact, strict=True)
                pages = [
                    Page((float(page.mediabox.width), float(page.mediabox.height)),
                         normalize(page.extract_text() or ""), {})
                    for page in pdf.pages
                ]
                errors.extend(f"pypdf: {error}" for error in semantic_errors(fixture, pages))
                independent = pdfium_pages(artifact)
                if len(independent) != len(pages):
                    errors.append("Reader page counts differ")
                errors.extend(f"PDFium: {error}" for error in semantic_errors(fixture, independent))
                job["pdf_size_breakdown"] = stored_pdf_bytes(pdf, artifact.stat().st_size)
            except Exception as error:
                errors.append(f"Audit failed: {type(error).__name__}: {error}")
        job["audit_errors"] = errors
        job["audit_status"] = "invalid" if errors else "valid"
        valid += not errors
    return {
        "mode": "full",
        "sampling_rule": "100% of attempted jobs",
        "attempts": audited,
        "audited": audited,
        "valid": valid,
        "fidelity_approved": False,
    }
