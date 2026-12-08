// @ts-check

/** @type {import('@docusaurus/types').Config} */
const config = {
  title: 'PDF Render',
  tagline: 'Experimental Rust HTML-to-PDF engine and benchmark workspace',
  url: 'https://igorfz.github.io',
  baseUrl: '/pdf-render/',
  organizationName: 'IgorFZ',
  projectName: 'pdf-render',
  trailingSlash: false,

  onBrokenLinks: 'throw',
  onBrokenAnchors: 'throw',

  i18n: {
    defaultLocale: 'en',
    locales: ['en', 'pt-BR', 'es'],
    localeConfigs: {
      en: { label: 'English', htmlLang: 'en-US' },
      'pt-BR': { label: 'Português (Brasil)', htmlLang: 'pt-BR' },
      es: { label: 'Español', htmlLang: 'es' },
    },
  },

  markdown: {
    format: 'md',
    mermaid: true,
    hooks: {
      onBrokenMarkdownLinks: 'throw',
    },
  },

  themes: ['@docusaurus/theme-mermaid'],

  presets: [
    [
      'classic',
      /** @type {import('@docusaurus/preset-classic').Options} */
      ({
        docs: {
          routeBasePath: '/',
          sidebarPath: './sidebars.js',
          numberPrefixParser: false,
          lastVersion: 'current',
          versions: {
            current: {
              label: 'Development',
              banner: 'unreleased',
            },
          },
        },
        blog: false,
        theme: {
          customCss: './src/css/custom.css',
        },
      }),
    ],
  ],

  themeConfig:
    /** @type {import('@docusaurus/preset-classic').ThemeConfig} */
    ({
      navbar: {
        title: 'PDF Render',
        items: [
          {
            type: 'docSidebar',
            sidebarId: 'docsSidebar',
            position: 'left',
            label: 'Documentation',
          },
          {
            type: 'localeDropdown',
            position: 'right',
          },
          {
            href: 'https://github.com/IgorFZ/pdf-render',
            label: 'GitHub',
            position: 'right',
          },
        ],
      },
      footer: {
        style: 'dark',
        links: [
          {
            title: 'Documentation',
            items: [
              { label: 'Overview', to: '/' },
              { label: 'Current usage', to: '/usage' },
              { label: 'Architecture', to: '/architecture' },
              { label: 'Roadmap', to: '/roadmap' },
            ],
          },
          {
            title: 'Project',
            items: [
              { label: 'Quality and release', to: '/quality' },
              { label: 'Translation status', to: '/translations' },
              { label: 'GitHub', href: 'https://github.com/IgorFZ/pdf-render' },
            ],
          },
        ],
        copyright: `PDF Render — Development documentation (staged from monorepo Markdown).`,
      },
      prism: {
        additionalLanguages: ['rust', 'bash', 'json', 'toml'],
      },
    }),
};

export default config;
