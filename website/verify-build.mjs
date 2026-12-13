import assert from 'node:assert/strict';
import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { posix, resolve, sep } from 'node:path';

// A successful Astro build can still ship a blank page under a project subpath.
const root = resolve(process.argv[2] ?? 'dist');
const home = readFileSync(resolve(root, 'index.html'), 'utf8');
assert.match(home, /<h1[ >]/, 'Missing homepage heading');
assert.match(home, /href="\/wsr\/cli\/"/, 'Missing CLI guide link');
assert.match(home, /href="\/wsr\/docs\/"/, 'Missing documentation hub link');
assert.match(home, /--dry-run --steps --timeouts/, 'Missing preview command');
assert.match(home, /Timeouts: declared values only; no defaults inferred; nothing enforced/, 'Missing timeout notice');
assert.match(home, /job timeout-minutes: 5/, 'Missing declared job timeout');

const assets = new Set();
for (const [, ref] of home.matchAll(/(?:href|src)="([^"]+)"/g)) {
  const url = new URL(ref, 'https://ectorial.github.io/wsr/');
  if (url.origin !== 'https://ectorial.github.io') continue;
  assert.ok(url.pathname.startsWith('/wsr/'), `Outside project base: ${ref}`);
  if (url.pathname.startsWith('/wsr/_astro/')) {
    assets.add(decodeURIComponent(url.pathname.slice('/wsr/'.length)));
  }
}
assert.ok([...assets].some(asset => asset.endsWith(".css")), "Missing homepage stylesheet");
for (const asset of assets) {
  const path = resolve(root, asset);
  assert.ok(path.startsWith(root + sep), `Outside build: ${asset}`);
  const file = statSync(path);
  assert.ok(file.isFile() && file.size > 0, `Invalid asset: ${asset}`);
}
console.log(`Verified homepage and ${assets.size} Astro assets`);

// Guides are rendered from canonical docs/ Markdown, not tracked copies.
const source = 'https://github.com/ectorial/wsr/blob/main/';
function verifyGuide(page, titleId, content, mapped) {
  const html = readFileSync(resolve(root, page, 'index.html'), 'utf8');
  const main = html.slice(html.indexOf('<main'), html.indexOf('</main>'));
  assert.equal(main.match(/<h1[ >]/g)?.length, 1, `${page} needs exactly one heading`);
  if (content) assert.match(main, new RegExp(`<h2 id="${content}"`), `Missing ${page} content`);
  assert.doesNotMatch(main, /\{%|%\}/, 'Liquid wrapper leaked');
  const ids = new Set([...main.matchAll(/ id="([^"]+)"/g)].map(([, id]) => id));
  assert.ok(ids.has(titleId), `Missing legacy ${page} title anchor`);
  const links = [...main.matchAll(/<a [^>]*href="([^"]+)"/g)].map(([, ref]) => ref);
  for (const ref of links) {
    if (ref.startsWith('#')) assert.ok(ids.has(ref.slice(1)), `Broken anchor: ${ref}`);
    else assert.match(ref, /^(https:\/\/|\/wsr\/)/, `Unmapped link: ${ref}`);
  }
  for (const ref of mapped) assert.ok(links.includes(ref), `Missing mapped link: ${ref}`);
  console.log(`Verified ${page} guide with ${links.length} links`);
  return main;
}
const cli = verifyGuide('cli', 'cli', 'current-scaffold', [
  `${source}crates/wsr-cli/src/lib.rs`,
  '/wsr/config/',
]);
const hub = verifyGuide('docs', 'wsr-documentation', 'ownership-map', [
  '/wsr/cli/',
  `${source}AGENTS.md`,
  '/wsr/context/',
  `${source}tests/README.md`,
]);

// Old Jekyll root bookmarks (/wsr/#heading) move to the hub through an exact allowlist.
const redirects = JSON.parse(home.match(/const legacy = (\[[^\]]*\]);/)?.[1] ?? 'null');
const headings = ['wsr-documentation', ...[...hub.matchAll(/<h2 id="([^"]+)"/g)].map(([, id]) => id)];
assert.deepEqual(redirects?.toSorted(), headings.toSorted(), 'Legacy hub anchors out of sync');
console.log(`Verified ${headings.length} legacy hub anchors`);

// Every docs/<section>/README.md is a guide at /wsr/<section>/. Relative links between
// loaded guides, including anchors, must reach the rendered target heading.
const docs = resolve(import.meta.dirname, '../docs');
const guides = { 'docs/README.md': 'docs' };
for (const dir of readdirSync(docs)) {
  if (existsSync(resolve(docs, dir, 'README.md'))) guides[`docs/${dir}/README.md`] = dir;
}
assert.equal(Object.keys(guides).length, 18, 'Expected 17 section guides plus the hub');
// Context articles beyond the README are pages at /wsr/context/<slug>/.
const articles = readdirSync(resolve(docs, 'context')).filter(f => f.endsWith('.md') && f !== 'README.md');
assert.equal(articles.length, 4, 'Expected four context articles');
for (const file of articles) guides[`docs/context/${file}`] = `context/${file.slice(0, -3)}`;
const pages = {};
for (const [path, page] of Object.entries(guides)) {
  const markdown = readFileSync(resolve(docs, '..', path), 'utf8');
  const title = markdown.match(/^# (.+)$/m)[1];
  const titleId = title.toLowerCase().replace(/[^\w\s-]/g, '').replace(/\s+/g, '-');
  const main = { docs: hub, cli }[page] ?? verifyGuide(page, titleId, null, []);
  const ids = new Set([...main.matchAll(/ id="([^"]+)"/g)].map(([, id]) => id));
  pages[page] = { path, markdown, main, ids };
}
let crossLinks = 0;
for (const { path, markdown, main } of Object.values(pages)) {
  for (const [, ref] of markdown.matchAll(/\]\((?![a-z]+:|#)([^)\s]+)\)/g)) {
    const [target, anchor] = ref.split('#');
    const page = guides[posix.normalize(posix.join(posix.dirname(path), target))];
    if (!page) continue;
    const href = `/wsr/${page}/${anchor ? `#${anchor}` : ''}`;
    assert.ok(main.includes(`href="${href}"`), `${path} missing internal link: ${href}`);
    if (anchor) assert.ok(pages[page].ids.has(anchor), `${path} broken anchor: ${href}`);
    crossLinks++;
  }
}
console.log(`Verified ${Object.keys(pages).length} guides and ${crossLinks} internal links`);

// Jekyll served context articles as /wsr/context/<slug>.html; those deep links stay as
// static copies of the canonical page, whose links and assets must not depend on location.
for (const file of articles) {
  const page = `context/${file.slice(0, -3)}`;
  const html = readFileSync(resolve(root, page, 'index.html'), 'utf8');
  assert.equal(readFileSync(resolve(root, `${page}.html`), 'utf8'), html, `Missing ${page}.html alias`);
  assert.match(html, new RegExp(`rel="canonical" href="https://ectorial.github.io/wsr/${page}/"`), `${page} canonical`);
  for (const [, ref] of html.matchAll(/(?:href|src)="([^"]+)"/g)) {
    assert.match(ref, /^(https?:\/\/|\/wsr\/|#|data:|mailto:)/, `${page}.html relative ref: ${ref}`);
  }
}
console.log(`Verified ${articles.length} context articles and .html aliases`);
