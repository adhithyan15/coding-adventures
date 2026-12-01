/**
 * render-activity.ts — placeholder until PF-019 lands the activity feed.
 */
export interface ActivityContext {
  readonly data: null;
}

export function renderRecentLessons(_limit: number | null, _ctx: ActivityContext): string {
  throw new Error("recent-lessons block needs the activity feed (PF-019)");
}

export function renderNowBuilding(_ctx: ActivityContext, _sectionId: string): string {
  throw new Error("now-building block needs the activity feed (PF-019)");
}
