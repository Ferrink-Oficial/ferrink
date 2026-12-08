// @ts-check

/** @type {import('@docusaurus/plugin-content-docs').SidebarsConfig} */
const sidebars = {
  docsSidebar: [
    'index',
    {
      type: 'category',
      label: 'Getting started',
      collapsed: false,
      items: ['usage', 'worker-protocol'],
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
        'roadmap/m1-m3',
        'roadmap/m4-m7',
        'roadmap/m8-m10',
        'roadmap/m11-documentation',
        'roadmap/validation',
      ],
    },
    {
      type: 'category',
      label: 'Quality and benchmark',
      collapsed: false,
      items: ['quality', 'm1-pipeline', 'benchmark', 'baseline', 'translations'],
    },
  ],
};

export default sidebars;
