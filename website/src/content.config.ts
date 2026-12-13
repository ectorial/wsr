import { existsSync } from 'node:fs';
import { readdir, readFile } from 'node:fs/promises';
import { posix } from 'node:path';
import { defineCollection } from 'astro:content';
import { docsLoader } from '@astrojs/starlight/loaders';
import { docsSchema } from '@astrojs/starlight/schema';

// Canonical guides, still published by Jekyll; the preview renders them without tracked copies.
// The hub keeps /wsr/docs/; each docs/<section>/README.md keeps its Jekyll /wsr/<section>/ URL.
const docsRoot = new URL('../../docs/', import.meta.url);
const guides: Record<string, string> = { docs: 'docs/README.md' };
for (const section of await readdir(docsRoot)) {
  if (existsSync(new URL(`${section}/README.md`, docsRoot))) guides[section] = `docs/${section}/README.md`;
}
// Context articles beyond the README keep their Jekyll stems at /wsr/context/<slug>/.
for (const file of await readdir(new URL('context/', docsRoot))) {
  if (file.endsWith('.md') && file !== 'README.md') guides[`context/${file.slice(0, -3)}`] = `docs/context/${file}`;
}
const sources = 'https://github.com/ectorial/wsr/blob/main/';
const pages = Object.fromEntries(Object.entries(guides).map(([id, path]) => [path, `/wsr/${id}/`]));

/** Drops the Jekyll wrapper and H1, and points relative links at site pages or GitHub sources. */
function prepareGuide(guidePath: string, markdown: string) {
  const title = markdown.match(/^# (.+)$/m)?.[1] ?? 'WSR';
  const body = markdown
    .replace(/^# .+\n/m, '')
    .replace(/^<!-- \{% (?:end)?raw %\} -->\n/gm, '')
    .replace(/\]\((?![a-z]+:|#)([^)\s]+)\)/g, (_, ref: string) => {
      const [path, anchor] = ref.split('#');
      const target = posix.normalize(posix.join(posix.dirname(guidePath), path));
      return `](${pages[target] ?? sources + target}${anchor ? `#${anchor}` : ''})`;
    });
  // Starlight gives the title its own _top ID. Retain Jekyll's title bookmark too.
  const titleId = title.toLowerCase().replace(/[^\w\s-]/g, '').replace(/\s+/g, '-');
  return { title, body: `<div id="${titleId}"></div>\n\n` + body };
}

const docs = docsLoader();

export const collections = {
  docs: defineCollection({
    loader: {
      name: 'wsr-docs-loader',
      async load(context) {
        await docs.load(context);
        for (const [id, guidePath] of Object.entries(guides)) {
          const fileURL = new URL(`../../${guidePath}`, import.meta.url);
          const { title, body } = prepareGuide(guidePath, await readFile(fileURL, 'utf8'));
          const data = await context.parseData({ id, data: { title } });
          const rendered = await context.renderMarkdown(body, { fileURL });
          // Starlight's own virtual-page path convention, used for sidebar placement.
          const filePath = `src/content/docs/${id}.md`;
          const digest = context.generateDigest(body);
          context.store.set({ id, data, body, rendered, digest, filePath });
        }
      },
    },
    schema: docsSchema(),
  }),
};
