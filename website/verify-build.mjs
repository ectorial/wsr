import assert from 'node:assert/strict';
import { readFileSync, statSync } from 'node:fs';
import { resolve, sep } from 'node:path';

// A successful Astro build can still ship a blank page under a project subpath.
const root = resolve(process.argv[2] ?? 'dist');
const home = readFileSync(resolve(root, 'index.html'), 'utf8');
assert.match(home, /<h1[ >]/, 'Missing homepage heading');
assert.match(home, /href="\/wsr\/cli\/"/, 'Missing CLI guide link');
assert.match(home, /href="\/wsr\/docs\/"/, 'Missing documentation hub link');
assert.match(home, /--dry-run --steps/, 'Missing preview command');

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
  assert.match(main, new RegExp(`<h2 id="${content}"`), `Missing ${page} content`);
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
verifyGuide('cli', 'cli', 'current-scaffold', [
  `${source}crates/wsr-cli/src/lib.rs`,
  `${source}docs/config/README.md`,
]);
const hub = verifyGuide('docs', 'wsr-documentation', 'ownership-map', [
  '/wsr/cli/',
  `${source}AGENTS.md`,
  `${source}docs/context/README.md`,
  `${source}tests/README.md`,
]);

// Old Jekyll root bookmarks (/wsr/#heading) move to the hub through an exact allowlist.
const redirects = JSON.parse(home.match(/const legacy = (\[[^\]]*\]);/)?.[1] ?? 'null');
const headings = ['wsr-documentation', ...[...hub.matchAll(/<h2 id="([^"]+)"/g)].map(([, id]) => id)];
assert.deepEqual(redirects?.toSorted(), headings.toSorted(), 'Legacy hub anchors out of sync');
console.log(`Verified ${headings.length} legacy hub anchors`);
