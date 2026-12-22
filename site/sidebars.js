// @ts-check

/** @type {import('@docusaurus/plugin-content-docs').SidebarsConfig} */
const sidebars = {
  docsSidebar: [
    'index',
    {
      type: 'category',
      label: 'Getting started',
      collapsed: false,
      items: ['usage', 'compatibility', 'invoice-profile', 'worker-protocol'],
    },
    {
      type: 'category',
      label: 'Architecture',
      collapsed: false,
      items: [
        'architecture',
        'architecture/001-monorepo',
        'architecture/002-engine-and-local-interfaces',
        'architecture/003-service-and-sdks',
        'architecture/004-distribution',
        'architecture/005-documentation-and-evidence',
      ],
    },
    {
      type: 'category',
      label: 'Roadmap',
      collapsed: false,
      items: [
        'roadmap',
        'roadmap/foundations-invoice-pagination',
        'roadmap/documents-performance-production-pdf',
        'roadmap/web-publishing-ecosystem',
        'roadmap/documentation-experience',
        'roadmap/validation',
      ],
    },
    {
      type: 'category',
      label: 'Quality and benchmark',
      collapsed: false,
      items: ['quality', 'resilience-production', 'iso32000-conformance', 'm4-evidence', 'development-pipeline', 'benchmark', 'baseline', 'translations'],
    },
  ],
};

export default sidebars;
