import assert from 'node:assert/strict';
import { readdirSync, readFileSync, statSync } from 'node:fs';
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

// The parallel demo is a native disclosure with its own command and the exact dry-run output.
const demo = home.match(/<details[\s\S]*?<\/details>/)?.[0] ?? '';
assert.match(demo, /<summary[ >]/, 'Parallel demo needs a summary');
assert.ok(demo.includes('cargo run --locked -p wsr -- run .github/workflows/ci.yml --dry-run --layers --max-parallel 2'), 'Missing parallel command');
assert.ok(demo.includes(`Bounded rounds: at most 2 jobs per round in FIFO release order, assuming equal job durations; not a timing, capacity or execution guarantee
Round 1:
check-docs: needs [] (unevaluated: call)
check-fmt: needs [] (unevaluated: call)
Round 2:
check-lint: needs [] (unevaluated: call)
test: needs [] (unevaluated: call)</pre>`), 'Parallel output differs from wsr');
for (const text of ['unreleased', 'equal', 'unresolved']) assert.ok(demo.includes(text), `Demo missing: ${text}`);
assert.equal(home.match(/<button[^>]*\bdata-copy\b/g)?.length, 2, 'Each terminal needs a scoped copy button');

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
  assert.doesNotMatch(main.match(/<h1[^>]*>([^<]*)</)[1], /`/, `${page} heading shows Markdown`);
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

// The homepage separates today's static checks from planned execution and links the CLI details.
const scope = home.match(/<section[^>]*aria-labelledby="scope"[\s\S]*?<\/section>/)?.[0] ?? '';
for (const text of ['wsr list', 'run FILE --dry-run', '--check-linux', '--check-shells', 'isolated Linux']) {
  assert.ok(scope.includes(text), `Scope section missing: ${text}`);
}
assert.match(scope, /href="\/wsr\/cli\/#static-workflow-inspection"/, 'Scope section missing CLI link');
assert.match(cli, / id="static-workflow-inspection"/, 'CLI scope anchor missing');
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
// Other Markdown in each docs/<section>/ and the nested docs/provider/gha/ guide are pages
// at /wsr/<section>/<slug>/, like Jekyll's stems.
const sections = readdirSync(docs, { withFileTypes: true }).filter(e => e.isDirectory()).map(e => e.name);
const articles = [];
for (const section of [...sections, 'provider/gha']) {
  for (const file of readdirSync(resolve(docs, section)).filter(f => f.endsWith('.md'))) {
    if (file === 'README.md') guides[`docs/${section}/README.md`] = section;
    else articles.push(guides[`docs/${section}/${file}`] = `${section}/${file.slice(0, -3)}`);
  }
}
assert.equal(Object.keys(guides).length, 19 + articles.length, 'Expected the hub and 18 section guides');
assert.deepEqual(articles.filter(a => !a.startsWith('implementation/')).toSorted(), [
  'archive/cli-skeleton', 'archive/design-docs-refactor', 'context/architecture', 'context/decisions',
  'context/roadmap', 'context/status', 'development/documentation-layout', 'development/template-migration',
  'dx/java', 'dx/node', 'dx/python', 'provider/gha/architecture', 'provider/gha/compatibility',
  'provider/gha/state', 'provider/gha/validation', 'testing/coverage', 'testing/strategy',
], 'Unexpected section articles');
// Worker logs and inspection iterations: 46 articles beside docs/implementation/README.md.
assert.equal(articles.filter(a => a.startsWith('implementation/')).length, 46, 'Unexpected implementation articles');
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

// Jekyll served articles as /wsr/<section>/<slug>.html; those deep links stay as
// static copies of the canonical page, whose links and assets must not depend on location.
for (const page of articles) {
  const html = readFileSync(resolve(root, page, 'index.html'), 'utf8');
  assert.equal(readFileSync(resolve(root, `${page}.html`), 'utf8'), html, `Missing ${page}.html alias`);
  assert.match(html, new RegExp(`rel="canonical" href="https://ectorial.github.io/wsr/${page}/"`), `${page} canonical`);
  for (const [, ref] of html.matchAll(/(?:href|src)="([^"]+)"/g)) {
    assert.match(ref, /^(https?:\/\/|\/wsr\/|#|data:|mailto:)/, `${page}.html relative ref: ${ref}`);
  }
}
console.log(`Verified ${articles.length} section articles and .html aliases`);

// Jekyll also served the canonical Markdown and DX workflow examples as raw downloads at their
// docs/ paths; the build keeps byte-identical copies of exactly those files.
const raw = [...Object.keys(guides), ...['java', 'node', 'python'].map(l => `docs/dx/${l}.yml`)];
assert.equal(raw.length, 85, 'Expected 82 guides and 3 DX workflow examples');
for (const path of raw) {
  const built = readFileSync(resolve(root, path.slice('docs/'.length)));
  assert.ok(built.equals(readFileSync(resolve(docs, '..', path))), `Raw download differs: ${path}`);
}
console.log(`Verified ${raw.length} raw Markdown and YAML downloads`);
