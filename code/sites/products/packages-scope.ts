/**
 * packages-scope.ts — which packages get a page (PF-020b rollout).
 *
 * Stage 1 renders the packages of one product line end to end; stage 2 renders
 * every package (`null`).  The forme config and verify.ts read this one
 * constant, so the routes the build emits and the routes verify expects can
 * never disagree.
 */

export const PACKAGES_LINE: string | null = "Developer Infrastructure";
