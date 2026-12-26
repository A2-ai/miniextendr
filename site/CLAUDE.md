# Site Documentation

Pages in `site/content/manual/` are auto-generated from `docs/` by
`scripts/docs-to-site.sh` (1:1 conversion with TOML frontmatter derived
from each file's `# Title` line). **Edit files in `docs/`, not
`site/content/manual/`** — any direct edit there gets overwritten on
the next regeneration.

`site/content/manual/*.md` is gitignored except `_index.md`. CI
regenerates the manual via `bash scripts/docs-to-site.sh` before each
`zola build` in the pages workflow. Run the script locally before
`just site-build` / `just site-serve` to preview doc edits — the
generated files stay in your working tree but are no longer tracked.

After editing anything under `docs/`, commit only the `docs/` changes:

```bash
# Edit docs/SOMETHING.md, then:
bash scripts/docs-to-site.sh   # regenerate for local preview
just site-serve                # preview (optional)
git add docs/SOMETHING.md      # commit docs/ only — manual/ is gitignored
git commit
```

CI's existing regenerate-before-zola-build step keeps the deployed site
correct. You no longer need to `git add site/content/manual/`.

`just site-build` (`cd site && zola build`) and `just site-serve`
(`cd site && zola serve`) do **not** call `docs-to-site.sh`. Run the
script by hand when previewing doc edits locally.

Write inter-doc links using the file name in `docs/`. The manual generator
turns `SAFETY.md` and `./SAFETY.md` into `@/manual/safety.md` so Zola can
check the page and its anchor. `README.md` points to the manual index.
Links up to repository files or directories point to their GitHub locations.

Pages builds Zola, copies nightly rustdoc into `site/public/rustdoc/`, then adds the R package manual from `rpkg/man/` to the crate index. To preview both references locally, run `just doc-all` **after** `just site-build`. Zola replaces `site/public/` on each build. The API Docs page links to `rustdoc/r/miniextendr.html`. The Pages build checks the link there and on the combined index.

Verify links after editing:

```bash
just site-check   # = bash scripts/docs-to-site.sh + just tutorial-check + cd site && zola check
```

`zola check` validates both internal links (anchors, page paths) and
external URLs. Internal breakage means a cross-reference in `docs/`
points at a file that no longer exists; fix in `docs/`, not the
generated page. `site/config.toml` sets `[link_checker] internal_level =
"error"`, so a broken internal anchor fails the check, not just warns.
External URLs are `external_level = "warn"` — warn-only, NOT enforced in
CI, because external hosts bot-block CI runners (e.g. lib.rs returns 403)
and would make unrelated docs PRs flaky. External liveness is reviewed in
the quarterly skill-freshness/docs audit instead.

CI gates this on every PR that touches `docs/**`, `site/**`, or
`scripts/docs-to-site.sh` (the `Docs Link Check` job in `ci.yml` — separate
from the Pages deploy workflow, so a broken link fails the PR instead of
only being caught after merging to main).

**Compiled examples**: a ```` ```rust ```` block in `docs/*.md` or an
end-user skill (`minirextendr/inst/claude/skills/*/SKILL.md`) whose fence is
preceded by the line `<!-- docs-examples-check -->` is `cargo check`ed by
`just docs-examples-check` (CI: the `Docs Examples Check` job). Blocks marked
`<!-- docs-examples-check: name -->` with the same name compile as one module.
A marked block must compile as written, its own `use` lines included. Mark a
block once it is complete; leave fragments (`...`, `/* ... */`) unmarked.

**The full-project tutorial quotes `examples/pigworld/`**: the line before a
fence in `content/full-project-tutorial.md` names the file the block is copied
from (`<!-- from: src/rust/lib.rs -->`, or `<!-- all of: ... -->` when the
marked blocks add up to the whole file). `just tutorial-check` compares them
line for line, and Rust and TOML blocks can't leave the marker out. Commands and
output have no marker: run them yourself when you change them.

**Content is not templated**: Zola 0.23 (Tera2) renders every content file
as a Tera template, so `{{`/`{%` in Markdown would be evaluated. The docs
quote such text (rlang's `{{ col }}`, GitHub Actions' `${{ secrets.X }}`), so
`site/config.toml` sets `skip_content_templating = ["**/*.md"]` and every page
is plain Markdown. A page that needs a Tera component must be taken out of
that glob. CI's Zola version is pinned in two places: `ci.yml` (Docs Link
Check) and `pages.yml`.

**Cross-renderer anchor gotcha**: GitHub's heading slugifier and Zola's
disagree on several characters — most importantly, Zola always folds
underscores to hyphens (`Set_elt` → `set-elt`) while GitHub preserves them,
and the two disagree on em-dashes, slashes, and parentheses too. A heading
whose text is punctuation-free words joined by a colon or a bare hyphen
(`## NA and NULL handling`, `## Chunk-Based Fill`) slugifies identically on
both; anything with an underscore in the heading text cannot be made to
match on both renderers by rewording alone — retarget the link to a nearby
plain-word heading, or drop the link, rather than inventing a fake spelling
of the identifier. See `plans/2026-07-13-audit-doc-link-anchors.md` for the
full investigation.

Other files under `site/` (`templates/`, `sass/`, `static/`,
`config.toml`, landing pages like `content/_index.md` and
`content/getting-started.md`) are hand-written — edit those directly.
