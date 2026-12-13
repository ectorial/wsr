# WSR website

Astro builds the homepage and Starlight renders the guides directly from `docs/`.
Deployment is off by default. Check the Pages source and the live site to confirm which build is active.

## Local verification

Requires the Node and Bun versions pinned in `.github/workflows/website.yml`.

```sh
cd website
bun install --frozen-lockfile
bun run check
bun run build
node verify-build.mjs
```

The output is `website/dist/`. Serve it under `/wsr/` to test project-relative links and assets.

## Workflow stages

`.github/workflows/website.yml` runs the `preview` job on pull requests, `main` pushes and manual runs.
It checks, builds and verifies the site, then uploads the `wsr-website` artifact for review.

Only `main` pushes and manual runs on `main` also upload `website/dist/` as the Pages artifact.
Pull requests never do. The `deploy` job runs after `preview` for those same events, and only when
the repository variable `WSR_PAGES_DEPLOY` is `true`. It has `pages: write` and
`id-token: write` permissions. It uses the `github-pages` environment, runs no checkout, and
deploys one run at a time without cancelling a deployment in progress.
An unset variable skips deployment.

## Cutover

1. Confirm that the latest `main` run passed `preview` and uploaded the Pages artifact.
2. In repository settings, change Pages **Source** from *Deploy from a branch* (`main` `/docs`) to
   *GitHub Actions*. This changes the publishing source.
3. Set the repository variable `WSR_PAGES_DEPLOY` to `true`.
4. Run the workflow manually on `main`. Confirm that `deploy` succeeds and that the environment URL
   serves the Astro site, including the legacy `/wsr/<section>/<slug>.html` links.

Record the switch as working only after step 4 succeeds.

## Rollback

1. Unset `WSR_PAGES_DEPLOY` or set it to a value other than `true`. Later runs then skip `deploy`.
2. Change Pages **Source** back to *Deploy from a branch* with `main` and `/docs`.
   Pages rebuilds the Jekyll site from the canonical Markdown sources.

Keep `docs/` compatible with Jekyll until the cutover is accepted, so rollback remains possible.
