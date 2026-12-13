import assert from 'node:assert/strict';
import { readFileSync, statSync } from 'node:fs';
import { resolve, sep } from 'node:path';

// A successful Astro build can still ship a blank page under a project subpath.
const root = resolve(process.argv[2] ?? 'dist');
const home = readFileSync(resolve(root, 'index.html'), 'utf8');
assert.match(home, /<h1[ >]/, 'Missing homepage heading');
assert.match(home, /href="\/wsr\/cli\/"/, 'Missing CLI guide link');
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

// The CLI guide is rendered from canonical docs/cli/README.md, not a tracked copy.
const guide = readFileSync(resolve(root, 'cli', 'index.html'), 'utf8');
const main = guide.slice(guide.indexOf('<main'), guide.indexOf('</main>'));
assert.equal(main.match(/<h1[ >]/g)?.length, 1, 'CLI guide needs exactly one heading');
assert.match(main, /<h2 id="current-scaffold"/, 'Missing guide content');
assert.doesNotMatch(main, /\{%|%\}/, 'Liquid wrapper leaked');
const ids = new Set([...main.matchAll(/ id="([^"]+)"/g)].map(([, id]) => id));
assert.ok(ids.has('cli'), 'Missing legacy CLI title anchor');
const links = [...main.matchAll(/<a [^>]*href="([^"]+)"/g)].map(([, ref]) => ref);
for (const ref of links) {
  if (ref.startsWith('#')) assert.ok(ids.has(ref.slice(1)), `Broken anchor: ${ref}`);
  else assert.match(ref, /^(https:\/\/|\/wsr\/)/, `Unmapped link: ${ref}`);
}
const source = 'https://github.com/ectorial/wsr/blob/main/';
assert.ok(links.includes(`${source}crates/wsr-cli/src/lib.rs`), 'Missing mapped source link');
assert.ok(links.includes(`${source}docs/config/README.md`), 'Missing mapped docs link');
console.log(`Verified CLI guide with ${links.length} links`);
