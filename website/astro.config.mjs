import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import tailwind from '@tailwindcss/vite';
import { copyFile, readdir } from 'node:fs/promises';

// Jekyll served docs/<section>/<slug>.md at /wsr/<section>/<slug>.html, as the content loader's
// articles (provider/gha nested). Keep those deep links as copies of the
// canonical page; Starlight emits absolute links and assets, so they still resolve.
// Jekyll also served those Markdown sources and the DX workflow examples as raw downloads.
const docs = new URL('../docs/', import.meta.url);
const articleAliases = {
  name: 'wsr-article-aliases',
  hooks: {
    'astro:build:done': async ({ dir }) => {
      const raw = ['README.md', ...['java', 'node', 'python'].map((l) => `dx/${l}.yml`)];
      const sections = (await readdir(docs, { withFileTypes: true })).filter((e) => e.isDirectory()).map((e) => e.name);
      for (const section of [...sections, 'provider/gha']) {
        for (const file of await readdir(new URL(`${section}/`, docs))) {
          if (file.endsWith('.md')) raw.push(`${section}/${file}`);
          if (!file.endsWith('.md') || file === 'README.md') continue;
          const page = `${section}/${file.slice(0, -3)}`;
          await copyFile(new URL(`${page}/index.html`, dir), new URL(`${page}.html`, dir));
        }
      }
      for (const path of raw) await copyFile(new URL(path, docs), new URL(path, dir));
    },
  },
};

// Readers start at the hub, CLI and configuration; worker history stays folded away until opened
// or until it holds the current page. Autogeneration skips a directory's own README page, so each
// group names it first. verify-build.mjs checks every page appears exactly once.
const dir = (directory) => ({ autogenerate: { directory } });
const sidebar = [
  'docs',
  'cli',
  'config',
  { label: 'Project context', items: ['context', dir('context'), 'planning'] },
  {
    label: 'Subsystem design',
    items: ['engine', 'sandbox', 'security', 'policy', 'cache', 'sync', 'provisioning', 'observability'],
  },
  { label: 'GitHub Actions provider', items: ['provider', 'provider/gha', dir('provider/gha')] },
  { label: 'Language examples', items: [dir('dx')] },
  { label: 'Testing and evidence', items: ['testing', dir('testing'), 'evidence'] },
  { label: 'Contributor tooling', items: [dir('development')] },
  { label: 'Implementation history', collapsed: true, items: ['implementation', dir('implementation')] },
  { label: 'Archive', collapsed: true, items: ['archive', dir('archive')] },
];

export default defineConfig({
  site: 'https://ectorial.github.io',
  base: '/wsr/',
  integrations: [starlight({ title: 'WSR', sidebar }), articleAliases],
  vite: { plugins: [tailwind()] },
});
