// @ts-check

const GITHUB_REPO = process.env.FERRINK_GITHUB_REPO || 'https://github.com/ferrink/ferrink';

/** @type {import('@docusaurus/types').Config} */
const config = {
  title: 'Ferrink',
  tagline: 'The open-source document engine, built in Rust.',
  url: process.env.FERRINK_SITE_URL || 'https://ferrink.dev',
  baseUrl: process.env.FERRINK_BASE_URL || '/',
  organizationName: process.env.FERRINK_GITHUB_ORG || 'ferrink',
  projectName: process.env.FERRINK_GITHUB_PROJECT || 'ferrink',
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
        title: 'Ferrink',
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
            href: GITHUB_REPO,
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
              { label: 'GitHub', href: GITHUB_REPO },
            ],
          },
        ],
        copyright: `Ferrink — The open-source document engine, built in Rust (Apache-2.0).`,
      },
      prism: {
        additionalLanguages: ['rust', 'bash', 'json', 'toml'],
      },
    }),
};

export default config;
