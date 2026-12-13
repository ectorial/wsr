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
