import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import tailwind from '@tailwindcss/vite';

export default defineConfig({
  site: 'https://ectorial.github.io',
  base: '/wsr/',
  integrations: [starlight({ title: 'WSR' })],
  vite: { plugins: [tailwind()] },
});
