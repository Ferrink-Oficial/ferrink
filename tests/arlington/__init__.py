"""Evaluate the pinned mandatory rows on Ferrink's emitted object graph."""
import csv
from collections import Counter, defaultdict
from pathlib import Path

from pypdf import PdfReader
from pypdf.generic import (
    ArrayObject, DictionaryObject, FloatObject, IndirectObject, NameObject,
    NumberObject, StreamObject,
)

from .extract import REVISION


def matches(kind, value):
    if kind == "rectangle":
        return (isinstance(value, ArrayObject) and len(value) == 4
                and all(matches("number", item.get_object()) for item in value))
    if kind == "dictionary":
        return isinstance(value, DictionaryObject) and not isinstance(value, StreamObject)
    return isinstance(value, {
        "integer": NumberObject, "bitmask": NumberObject,
        "number": (NumberObject, FloatObject), "array": ArrayObject,
        "name": NameObject, "stream": StreamObject,
    }[kind])


def allowed(values, value):
    if values == "-":
        return True
    if values == "[fn:Eval(@Descent<=0)]":
        return value <= 0
    if values in ("[fn:Eval(@Count>0)]", "[fn:Eval(@Size>0)]"):
        return value > 0
    if values == "[fn:Eval(@Count>=0)]":
        return value >= 0
    if "fn:" in values:
        raise ValueError(values)
    return value[1:] in values.split(";")[0].strip("[]").split(",")


def check(path, version):
    rules = defaultdict(list)
    with Path(__file__).with_name(version + ".tsv").open(encoding="utf8") as source:
        for row in csv.DictReader(source, delimiter="\t"):
            rules[row["Table"]].append(row)
    counts = Counter()
    errors = []

    def validate(table, obj, inherited=None):
        if not rules[table]:
            raise ValueError(table)
        counts[table] += 1
        for row in rules[table]:
            key = "/" + row["Key"]
            raw = obj.get(key)
            if raw is None and row["Inheritable"] == "TRUE" and inherited:
                raw = inherited.get(key)
            value = raw.get_object() if raw is not None else None
            ref = isinstance(raw, IndirectObject)
            mode = row["IndirectReference"]
            # FALSE permits either representation. Encoding streams alone
            # require an indirect reference in the [FALSE];[TRUE] pair.
            indirect = (mode == "TRUE" or (mode == "[FALSE];[TRUE]" and isinstance(value, StreamObject))
                        or (mode == "fn:MustBeIndirect(fn:BeforeVersion(2.0))" and version == "1.7"))
            if (not any(matches(kind, value) for kind in row["Type"].split(";"))
                    or (indirect and not ref) or (mode == "fn:MustBeDirect()" and ref)
                    or (not isinstance(value, StreamObject) and not allowed(row["PossibleValues"], value))):
                errors.append(table + key)

    reader = PdfReader(path, strict=True)
    seen = set()

    def children(obj, key):
        raw = obj.get(key)
        value = raw.get_object() if raw is not None else None
        # validate() already reported missing or mistyped mandatory entries.
        if isinstance(value, ArrayObject):
            for item in value:
                child = item.get_object()
                if matches("dictionary", child):
                    yield child
                else:
                    errors.append(f"invalid dictionary in {key}")

    def visit(node, inherited, root=False):
        if id(node) in seen:
            errors.append("PageTreeNode/Kids")
            return
        seen.add(id(node))
        if root or node.get("/Type") == "/Pages" or "/Kids" in node:
            validate("PageTreeNodeRoot" if root else "PageTreeNode", node)
            inherited = {**inherited, **{k: node.get(k) for k in ("/Resources", "/MediaBox") if k in node}}
            for kid in children(node, "/Kids"):
                visit(kid, inherited)
            return
        validate("PageObject", node, inherited)
        resources = node.get("/Resources", inherited.get("/Resources"))
        if resources is None:
            return
        resources = resources.get_object()
        if "/Font" in resources:
            for font in resources["/Font"].values():
                font = font.get_object()
                if font.get("/Subtype") == "/Type0":
                    validate("FontType0", font)
                    for cid in children(font, "/DescendantFonts"):
                        if cid.get("/Subtype") == "/CIDFontType2":
                            validate("FontCIDType2", cid)
                            descriptor = cid.get("/FontDescriptor")
                            if descriptor is not None and matches("dictionary", descriptor.get_object()):
                                validate("FontDescriptorCIDType2", descriptor.get_object())

    try:
        validate("FileTrailer", reader.trailer)
        catalog = reader.trailer["/Root"]
        validate("Catalog", catalog)
        visit(catalog["/Pages"], {}, True)
    except (KeyError, TypeError, AttributeError) as exc:
        errors.append(f"invalid object graph: {exc}")
    return {"objects": counts, "errors": errors}
