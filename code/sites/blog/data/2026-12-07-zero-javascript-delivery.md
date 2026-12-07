---
title: Zero JavaScript is a delivery contract
date: 2026-12-07
excerpt: Why Forme builds complete HTML first, where edge caching helps, and what zero JavaScript does not prove.
---

# Zero JavaScript is a delivery contract

## Start with the first Forme commit

The earliest Forme specification in this repository was committed on
April 23, 2026:
[FM00 in commit 95101a31a67](https://github.com/adhithyan15/coding-adventures/blob/95101a31a67f99b9742bc7d1dbe9c64953894d1d/code/specs/FM00-forme-vision.md),
through [PR #1153](https://github.com/adhithyan15/coding-adventures/pull/1153).
It began with a problem shared by blogs, documentation and typesetting tools:
each gathers, parses, collects, transforms, renders and emits content, but
those stages are commonly tied to one output product.

That first spec proposed making the stages and their intermediate
representations reusable. It also explicitly proposed that a page without
interactivity ship zero bytes of JavaScript. This was part of the original
delivery model, rather than a performance claim added after implementation.

The typed stage contract followed on May 15 in
[PR #3285](https://github.com/adhithyan15/coding-adventures/pull/3285),
with the pipeline runtime in
[PR #3298](https://github.com/adhithyan15/coding-adventures/pull/3298).
The original spec also describes longer-term outputs; those goals are not
evidence that every backend is implemented today.

## Start with the document

A reader follows a link to documentation. The useful result is the document:
its headings, examples, links and navigation. Forme builds that result ahead
of time. A static page arrives as complete HTML with its CSS and declared
assets, ready for the browser to render.

That is the starting point behind **zero JavaScript by default**. The page
does not need a client framework to reconstruct its content after loading.
There is no baseline JavaScript bundle to fetch, parse and execute, and no
hydration step before the document can be used.

## What this changes for a reader

Removing that work can help on a slow network or a device with a busy CPU.
Links remain ordinary links, and static content stays available with
JavaScript disabled. The browser still has real work to do: download HTML,
CSS and images, calculate layout and paint the result. An oversized image or
stylesheet can make a zero-JavaScript page slow too.

We therefore treat zero JavaScript as a delivery contract we can inspect,
alongside performance and accessibility measurements. It is not a speedup
percentage or a substitute for testing the actual page.

## What this changes at the edge

Forme's static output is a set of files. A static host, object store or CDN
can deliver those files without executing Forme for each request. Requests
do not need a rendering server to turn the source Markdown into HTML.

Caching still needs a policy. Your host decides cache lifetimes, validators,
revalidation and invalidation. A CDN can serve a cached response near a
reader when its configuration and request allow it; zero JavaScript alone
does not guarantee a cache hit or configure HTTP headers.

Content-addressed assets help distinguish changed bytes. HTML freshness
still matters: a fast cache serving an outdated document is not a successful
publish. Measure origin work and cache behavior in the deployment where the
site actually runs.

## Interactivity belongs to the route that needs it

Some pages need search, an editor or another interactive component. Forme's
interactivity declarations let the build associate scripts with the routes
that request them. A neighboring static article should not inherit that
JavaScript merely because another page uses a widget.

The existing Hello, Forme article demonstrates an optional interactive
pipeline explorer. Its content also has a static fallback. The product site
uses a stricter profile: its verifier rejects script tags entirely.

## Inspect the output yourself

From a source checkout, build the product site and inspect the Forme page:

```sh
cd code/sites/products
npm run build:clean
node --input-type=module <<'JS'
import { readFileSync } from 'node:fs';
const html = readFileSync('dist/products/forme/index.html', 'utf8');
const scripts = [...html.matchAll(/<script\b/gi)].length;
if (scripts !== 0) throw new Error('Expected a static Forme page');
console.log(`${scripts} script tags`);
JS
```

The inspection prints `0 script tags`. The build's own verifier also checks
the emitted files against their recorded hashes. The
[published build report](/coding-adventures/products/build-report/) makes
those hashes inspectable, while the reproducibility test compares two clean
builds. These checks answer different questions from a browser performance
measurement.

## The rest of the contract still needs validation

Static output does not remove HTML injection, unsafe URLs, parser resource
exhaustion, build-time filesystem access or compromised publishing tools.
The Markdown parser, HTML renderer, asset resolver, stage runner and deploy
adapters each need their own validation evidence.

Our next increments qualify normal behavior, hostile inputs, properties,
recorded fuzz cases, capability-scoped sandbox runs and code quality for
each component. Existing feature tests and site-quality gates are useful
evidence; they are not an exhaustive bill of health for the whole stack.

Read the [Forme overview](/coding-adventures/products/forme/) and its
[documentation](/coding-adventures/products/forme/docs/) for the shipped
pipeline, examples and current limitations.
