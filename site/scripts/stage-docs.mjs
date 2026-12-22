#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WEBSITE_ROOT = path.resolve(__dirname, '..');
const REPO_ROOT = path.resolve(WEBSITE_ROOT, '..');
const GITHUB_REPO = process.env.FERRINK_GITHUB_REPO || 'https://github.com/ferrink/ferrink';

/**
 * Canonical doc IDs mapped to source files per locale.
 * When a translation is pending, the Portuguese source is staged with an explicit notice.
 */
const DOCS = [
  {
    id: 'index',
    slug: '/',
    sources: {
      en: 'README.md',
      'pt-BR': 'docs/pt-BR/README.md',
      es: 'docs/es/README.md',
    },
  },
  {
    id: 'usage',
    sources: {
      en: 'docs/en/usage.md',
      'pt-BR': 'docs/usage.md',
      es: 'docs/es/usage.md',
    },
  },
  {
    id: 'compatibility',
    sources: {
      en: 'docs/en/compatibility.md',
      'pt-BR': 'docs/compatibility.md',
      es: 'docs/es/compatibility.md',
    },
  },
  {
    id: 'invoice-profile',
    sources: {
      en: 'docs/en/invoice-profile.md',
      'pt-BR': 'docs/invoice-profile.md',
      es: 'docs/es/invoice-profile.md',
    },
  },
  {
    id: 'm4-evidence',
    sources: {
      en: 'docs/en/m4-evidence.md',
      'pt-BR': 'docs/m4-evidence.md',
      es: 'docs/es/m4-evidence.md',
    },
  },
  {
    id: 'worker-protocol',
    sources: {
      en: 'docs/en/worker-protocol.md',
      'pt-BR': 'docs/worker-protocol.md',
      es: 'docs/es/worker-protocol.md',
    },
  },
  {
    id: 'resilience-production',
    sources: {
      en: 'docs/en/resilience-production.md',
      'pt-BR': 'docs/resilience-production.md',
      es: 'docs/es/resilience-production.md',
    },
  },
  {
    id: 'iso32000-conformance',
    sources: {
      en: 'docs/en/iso32000-conformance.md',
      'pt-BR': 'docs/iso32000-conformance.md',
      es: 'docs/es/iso32000-conformance.md',
    },
  },
  {
    id: 'architecture',
    sources: {
      en: 'docs/en/architecture.md',
      'pt-BR': 'docs/architecture.md',
      es: 'docs/es/architecture.md',
    },
  },
  {
    id: 'architecture/001-monorepo',
    sources: {
      en: 'docs/en/architecture/001-monorepo.md',
      'pt-BR': 'docs/pt-BR/architecture/001-monorepo.md',
      es: 'docs/es/architecture/001-monorepo.md',
    },
  },
  {
    id: 'architecture/002-engine-and-local-interfaces',
    sources: {
      en: 'docs/en/architecture/002-engine-and-local-interfaces.md',
      'pt-BR': 'docs/pt-BR/architecture/002-engine-and-local-interfaces.md',
      es: 'docs/es/architecture/002-engine-and-local-interfaces.md',
    },
  },
  {
    id: 'architecture/003-service-and-sdks',
    sources: {
      en: 'docs/en/architecture/003-service-and-sdks.md',
      'pt-BR': 'docs/pt-BR/architecture/003-service-and-sdks.md',
      es: 'docs/es/architecture/003-service-and-sdks.md',
    },
  },
  {
    id: 'architecture/004-distribution',
    sources: {
      en: 'docs/en/architecture/004-distribution.md',
      'pt-BR': 'docs/pt-BR/architecture/004-distribution.md',
      es: 'docs/es/architecture/004-distribution.md',
    },
  },
  {
    id: 'architecture/005-documentation-and-evidence',
    sources: {
      en: 'docs/en/architecture/005-documentation-and-evidence.md',
      'pt-BR': 'docs/pt-BR/architecture/005-documentation-and-evidence.md',
      es: 'docs/es/architecture/005-documentation-and-evidence.md',
    },
  },
  {
    id: 'quality',
    sources: {
      en: 'docs/en/quality.md',
      'pt-BR': 'docs/quality.md',
      es: 'docs/es/quality.md',
    },
  },
  {
    id: 'development-pipeline',
    sources: {
      en: 'docs/en/development-pipeline.md',
      'pt-BR': 'docs/development-pipeline.md',
      es: 'docs/es/development-pipeline.md',
    },
  },
  {
    id: 'roadmap',
    sources: {
      en: 'docs/en/roadmap.md',
      'pt-BR': 'docs/roadmap.md',
      es: 'docs/es/roadmap.md',
    },
  },
  {
    id: 'roadmap/foundations-invoice-pagination',
    sources: {
      en: 'docs/en/roadmap/foundations-invoice-pagination.md',
      'pt-BR': 'docs/roadmap/foundations-invoice-pagination.md',
      es: 'docs/es/roadmap/foundations-invoice-pagination.md',
    },
  },
  {
    id: 'roadmap/documents-performance-production-pdf',
    sources: {
      en: 'docs/en/roadmap/documents-performance-production-pdf.md',
      'pt-BR': 'docs/roadmap/documents-performance-production-pdf.md',
      es: 'docs/es/roadmap/documents-performance-production-pdf.md',
    },
  },
  {
    id: 'roadmap/web-publishing-ecosystem',
    sources: {
      en: 'docs/en/roadmap/web-publishing-ecosystem.md',
      'pt-BR': 'docs/roadmap/web-publishing-ecosystem.md',
      es: 'docs/es/roadmap/web-publishing-ecosystem.md',
    },
  },
  {
    id: 'roadmap/documentation-experience',
    sources: {
      en: 'docs/en/roadmap/documentation-experience.md',
      'pt-BR': 'docs/roadmap/documentation-experience.md',
      es: 'docs/es/roadmap/documentation-experience.md',
    },
  },
  {
    id: 'roadmap/validation',
    sources: {
      en: 'docs/en/roadmap/validation.md',
      'pt-BR': 'docs/roadmap/validation.md',
      es: 'docs/es/roadmap/validation.md',
    },
  },
  {
    id: 'benchmark',
    sources: {
      en: 'docs/en/benchmark.md',
      'pt-BR': 'docs/benchmark.md',
      es: 'docs/es/benchmark.md',
    },
  },
  {
    id: 'baseline',
    sources: {
      en: 'bench/baseline/README.md',
      'pt-BR': 'docs/pt-BR/baseline.md',
      es: 'docs/es/baseline.md',
    },
  },
  {
    id: 'translations',
    sources: {
      en: 'docs/TRANSLATIONS.md',
      'pt-BR': 'docs/TRANSLATIONS.md',
      es: 'docs/TRANSLATIONS.md',
    },
  },
];

const LOCALES = ['en', 'pt-BR', 'es'];

const PENDING_NOTICE = {
  en: '> **Translation pending:** this page currently shows the Portuguese source while the English translation is in progress.',
  es: '> **Traducción pendiente:** esta página muestra actualmente la fuente en portugués mientras la traducción al español está en curso.',
};

// Map any known repo-relative source file to its canonical Docusaurus doc ID.
const repoPathToDocId = new Map();
for (const doc of DOCS) {
  for (const rel of Object.values(doc.sources)) {
    repoPathToDocId.set(rel, doc.id);
  }
}

function targetDirForLocale(locale) {
  if (locale === 'en') {
    return path.join(WEBSITE_ROOT, 'docs');
  }
  return path.join(WEBSITE_ROOT, 'i18n', locale, 'docusaurus-plugin-content-docs', 'current');
}

function stripLanguageSwitchLine(content) {
  const lines = content.split('\n');
  const filtered = lines.filter((line) => {
    const trimmed = line.trim();
    if (/^\*\*(Languages|Idiomas):\*\*/.test(trimmed)) return false;
    if (/^\*\*English\*\*\s*·\s*\[Português/.test(trimmed)) return false;
    if (/^\[English\]\([^)]+\)\s*·\s*\*\*Português/.test(trimmed)) return false;
    if (/^\[English\]\([^)]+\)\s*·\s*\[Português/.test(trimmed) && /\*\*Español\*\*/.test(trimmed)) return false;
    return true;
  });
  return filtered.join('\n').replace(/\n{3,}/g, '\n\n');
}

function insertPendingNotice(content, locale) {
  const notice = PENDING_NOTICE[locale];
  if (!notice) return content;
  const lines = content.split('\n');
  const h1Index = lines.findIndex((line) => line.startsWith('# '));
  if (h1Index === -1) {
    return `${notice}\n\n${content}`;
  }
  lines.splice(h1Index + 1, 0, '', notice);
  return lines.join('\n');
}

function rewriteLinks(content, sourceRelPath, currentDocId) {
  const sourceAbsDir = path.dirname(path.join(REPO_ROOT, sourceRelPath));
  const currentStagedDir = path.posix.dirname(`${currentDocId}.md`);

  return content.replace(/\[([^\]]+)\]\(([^)]+)\)/g, (match, label, rawTarget) => {
    if (
      rawTarget.startsWith('http://') ||
      rawTarget.startsWith('https://') ||
      rawTarget.startsWith('mailto:') ||
      rawTarget.startsWith('#')
    ) {
      return match;
    }

    const hashIdx = rawTarget.indexOf('#');
    const pathPart = hashIdx === -1 ? rawTarget : rawTarget.slice(0, hashIdx);
    const hashPart = hashIdx === -1 ? '' : rawTarget.slice(hashIdx);

    const resolvedAbs = path.resolve(sourceAbsDir, pathPart);
    const resolvedRepoRel = path.relative(REPO_ROOT, resolvedAbs).split(path.sep).join('/');

    if (repoPathToDocId.has(resolvedRepoRel)) {
      const targetDocId = repoPathToDocId.get(resolvedRepoRel);
      let rel = path.posix.relative(currentStagedDir, `${targetDocId}.md`);
      if (!rel.startsWith('.')) {
        rel = `./${rel}`;
      }
      return `[${label}](${rel}${hashPart})`;
    }

    if (fs.existsSync(resolvedAbs)) {
      const kind = fs.statSync(resolvedAbs).isDirectory() ? 'tree' : 'blob';
      const urlPath = resolvedRepoRel === '' ? '' : `/${resolvedRepoRel}`;
      return `[${label}](${GITHUB_REPO}/${kind}/main${urlPath}${hashPart})`;
    }

    throw new Error(`Unresolvable link ${rawTarget} in ${sourceRelPath}`);
  });
}

function buildFrontmatter(doc) {
  const lines = ['---'];
  if (doc.slug) {
    lines.push(`slug: ${doc.slug}`);
  }
  lines.push('---', '');
  return doc.slug ? lines.join('\n') : '';
}

for (const locale of LOCALES) {
  const outDir = targetDirForLocale(locale);
  fs.rmSync(outDir, { recursive: true, force: true });
  fs.mkdirSync(outDir, { recursive: true });

  for (const doc of DOCS) {
    const sourceRel = doc.sources[locale];
    const sourceAbs = path.join(REPO_ROOT, sourceRel);
    if (!fs.existsSync(sourceAbs)) {
      throw new Error(`Missing source file for ${doc.id} (${locale}): ${sourceRel}`);
    }

    let content = fs.readFileSync(sourceAbs, 'utf-8');
    content = stripLanguageSwitchLine(content);
    if (doc.pendingLocales?.includes(locale)) {
      content = insertPendingNotice(content, locale);
    }
    content = rewriteLinks(content, sourceRel, doc.id);
    content = buildFrontmatter(doc) + content;

    const destAbs = path.join(outDir, `${doc.id}.md`);
    fs.mkdirSync(path.dirname(destAbs), { recursive: true });
    fs.writeFileSync(destAbs, content, 'utf-8');
  }
}

console.log(`Staged ${DOCS.length} documents across ${LOCALES.length} locales (${LOCALES.join(', ')}).`);
