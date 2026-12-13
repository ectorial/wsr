import { readFile } from 'node:fs/promises';
import { posix } from 'node:path';
import { defineCollection } from 'astro:content';
import { docsLoader } from '@astrojs/starlight/loaders';
import { docsSchema } from '@astrojs/starlight/schema';

// Canonical guide, still published by Jekyll; the preview renders it without a tracked copy.
const guidePath = 'docs/cli/README.md';
const guideUrl = new URL(`../../${guidePath}`, import.meta.url);
const sources = 'https://github.com/ectorial/wsr/blob/main/';

/** Drops the Jekyll wrapper and H1, and points relative links at GitHub sources. */
function prepareGuide(markdown: string) {
  const title = markdown.match(/^# (.+)$/m)?.[1] ?? 'CLI';
  const body = markdown
    .replace(/^# .+\n/m, '')
    .replace(/^<!-- \{% (?:end)?raw %\} -->\n/gm, '')
    .replace(/\]\((?![a-z]+:|#)([^)\s]+)\)/g, (_, ref: string) => {
      const [path, anchor] = ref.split('#');
      const target = posix.normalize(posix.join(posix.dirname(guidePath), path));
      return `](${sources}${target}${anchor ? `#${anchor}` : ''})`;
    });
  // Starlight gives the title its own _top ID. Retain Jekyll's #cli bookmark too.
  return { title, body: '<div id="cli"></div>\n\n' + body };
}

const docs = docsLoader();

export const collections = {
  docs: defineCollection({
    loader: {
      name: 'wsr-docs-loader',
      async load(context) {
        await docs.load(context);
        const { title, body } = prepareGuide(await readFile(guideUrl, 'utf8'));
        const data = await context.parseData({ id: 'cli', data: { title } });
        const rendered = await context.renderMarkdown(body, { fileURL: guideUrl });
        // Starlight's own virtual-page path convention, used for sidebar placement.
        const filePath = 'src/content/docs/cli.md';
        const digest = context.generateDigest(body);
        context.store.set({ id: 'cli', data, body, rendered, digest, filePath });
      },
    },
    schema: docsSchema(),
  }),
};
