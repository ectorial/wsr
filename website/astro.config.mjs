import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import tailwind from '@tailwindcss/vite';
import { copyFile, readdir } from 'node:fs/promises';

// Jekyll served docs/context/<slug>.md at /wsr/context/<slug>.html. Keep those deep links as
// copies of the canonical page; Starlight emits absolute links and assets, so they still resolve.
const contextAliases = {
  name: 'wsr-context-aliases',
  hooks: {
    'astro:build:done': async ({ dir }) => {
      const context = new URL('context/', dir);
      for (const entry of await readdir(context, { withFileTypes: true })) {
        if (entry.isDirectory()) await copyFile(new URL(`${entry.name}/index.html`, context), new URL(`${entry.name}.html`, context));
      }
    },
  },
};

export default defineConfig({
  site: 'https://ectorial.github.io',
  base: '/wsr/',
  integrations: [starlight({ title: 'WSR' }), contextAliases],
  vite: { plugins: [tailwind()] },
});
