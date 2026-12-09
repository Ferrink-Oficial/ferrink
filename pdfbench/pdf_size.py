"""Break down stored PDF stream payloads without decompressing them."""

from pypdf.generic import ArrayObject, DictionaryObject, IndirectObject, StreamObject


def stored_pdf_bytes(reader, file_size):
    """Count each reachable stream once. Residual includes syntax and xref bytes."""
    totals = dict(font_stream_bytes=0, image_stream_bytes=0, content_stream_bytes=0,
                  other_stream_bytes=0)
    pending = [(reader.trailer, None)]
    visited = set()
    while pending:
        value, category = pending.pop()
        if isinstance(value, IndirectObject):
            identity = ("indirect", value.idnum, value.generation)
            if identity in visited:
                continue
            visited.add(identity)
            value = value.get_object()
            if not isinstance(value, (DictionaryObject, ArrayObject)):
                continue
        else:
            if not isinstance(value, (DictionaryObject, ArrayObject)):
                continue
            identity = ("direct", id(value))
            if identity in visited:
                continue
            visited.add(identity)
        if isinstance(value, StreamObject):
            if value.get("/Type") != "/XRef":
                if value.get("/Subtype") == "/Image":
                    category = "image_stream_bytes"
                # pypdf's pinned version stores the on-disk payload here. get_data()
                # would inflate compressed streams and misstate the file-size share.
                totals[category or "other_stream_bytes"] += len(value._data)
        if isinstance(value, ArrayObject):
            pending.extend((item, category) for item in value)
        else:
            for key, item in value.items():
                target = None
                if key in ("/FontFile", "/FontFile2", "/FontFile3"):
                    target = "font_stream_bytes"
                elif key == "/Contents" and value.get("/Type") == "/Page":
                    target = "content_stream_bytes"
                pending.append((item, target))
    totals["residual_bytes"] = file_size - sum(totals.values())
    if totals["residual_bytes"] < 0:
        raise ValueError("reachable stream payloads exceed the PDF file size")
    return totals
