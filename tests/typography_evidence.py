"""Reproduce the isolated typography comparison; writes PDFs and PNGs to /tmp/m8-typography."""
import sys, json, io, hashlib, traceback
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bench import corpus
from tests import real_document_validation as v
import weasyprint, pypdf, pypdfium2
root=Path('/tmp/m8-typography')
root.mkdir(parents=True, exist_ok=True)
corpus.generate(root)
v.WORKER=str(Path(__file__).resolve().parents[1] / 'target/debug/pdf-worker')
h=root/'typography.html'
n=v.render_native(h); w=weasyprint.HTML(filename=str(h)).write_pdf()
(root/'native.pdf').write_bytes(n); (root/'weasy.pdf').write_bytes(w)
t=json.loads(v.THRESHOLDS_PATH.read_text()); spec=t['corpus_fixtures']['typography']
print('weasyprint', weasyprint.__version__, 'pypdf', pypdf.__version__)
print('sha256 html/native/weasy', *(hashlib.sha256(b).hexdigest() for b in (h.read_bytes(),n,w)))
failed = False
try:
 print('gate',json.dumps(v.validate_rendered_document('typography',n,w,spec,t)))
except Exception as e:
 failed = True
 print('gate FAILED:',repr(e)); traceback.print_exc()
for label,b in [('native',n),('weasy',w)]:
 pdf=pypdf.PdfReader(io.BytesIO(b),strict=True); doc=pypdfium2.PdfDocument(b)
 print(label,'pages',len(pdf.pages),'fonts',v.verify_embedded_fonts(pdf) if label=='native' else 'not checked')
 print(label,'pypdf text',repr(v.normalize_text(' '.join(p.extract_text() or '' for p in pdf.pages))))
 print(label,'pdfium text',repr(v.normalize_text(' '.join(doc[i].get_textpage().get_text_bounded() for i in range(len(doc))))))
for i in range(min(len(pypdfium2.PdfDocument(n)),len(pypdfium2.PdfDocument(w)))):
 a=pypdfium2.PdfDocument(n)[i].render(scale=t['dpi']/72).to_pil().convert('RGB'); b=pypdfium2.PdfDocument(w)[i].render(scale=t['dpi']/72).to_pil().convert('RGB')
 a.save(root/f'native-{i}.png'); b.save(root/f'weasy-{i}.png')
 print('pixel diff fraction',v.raster_diff_fraction(a,b,t['pixel_delta']),'dpi',t['dpi'],'delta',t['pixel_delta'])

if failed:
    sys.exit(1)
