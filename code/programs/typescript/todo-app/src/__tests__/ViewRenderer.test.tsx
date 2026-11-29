/**
 * ViewRenderer.test.tsx — Component tests for the ViewRenderer routing component.
 *
 * ViewRenderer is the "router inside the views engine": given a viewId, it
 * looks up the view in the store, reads config.type, and renders the right
 * component:
 *   "list"     → TaskList (#summary-bar)
 *   "kanban"   → KanbanView (#kanban-view)
 *   "calendar" → CalendarViewWrapper (region "Task calendar")
 *
 * We hydrate the real singleton store via stateLoadAction() before each test
 * (matching journal-app component tests) so no module mocking is required.
 */

import { describe, it, expect, vi, beforeEach, afterEach } from "./test-utils.js";
import { render, screen, cleanup } from "@testing-library/react";
import { ViewRenderer } from "../components/ViewRenderer.js";
import { store } from "../state.js";
import { stateLoadAction } from "../actions.js";
import { createGregorianCalendar } from "../calendar-settings.js";
import type { SavedView } from "../views.js";

// ── Fixtures ─────────────────────────────────────────────────────────────────

const DEFAULT_FILTER = {
  statusFilter: null,
  priorityFilter: null,
  categoryFilter: "",
  searchQuery: "",
};

function makeListView(id: string): SavedView {
  return {
    id,
    name: "All Tasks",
    config: { type: "list", filter: DEFAULT_FILTER, sortField: "createdAt", sortDirection: "desc" },
    sortOrder: 0,
    isBuiltIn: true,
    createdAt: 0,
    updatedAt: 0,
  };
}

function makeKanbanView(id: string): SavedView {
  return {
    id,
    name: "Board",
    config: { type: "kanban", filter: DEFAULT_FILTER, groupByField: "status" },
    sortOrder: 1,
    isBuiltIn: true,
    createdAt: 0,
    updatedAt: 0,
  };
}

function makeCalendarView(id: string): SavedView {
  return {
    id,
    name: "This Month",
    config: {
      type: "calendar",
      filter: DEFAULT_FILTER,
      dateField: "dueDate",
      granularity: "month",
      dateRange: { type: "rolling", unit: "month", count: 1 },
      calendarId: "gregorian",
    },
    sortOrder: 2,
    isBuiltIn: true,
    createdAt: 0,
    updatedAt: 0,
  };
}

function loadViews(views: SavedView[]) {
  store.dispatch(
    stateLoadAction([], views, [createGregorianCalendar()], views[0]?.id ?? "", [], []),
  );
}

const noop = () => {};

beforeEach(() => {
  loadViews([]);
});

afterEach(() => {
  cleanup();
});

// ── Tests ─────────────────────────────────────────────────────────────────────

describe("ViewRenderer", () => {
  // ── List view ──────────────────────────────────────────────────────────────

  it("renders TaskList for a list view config", () => {
    loadViews([makeListView("all-tasks")]);

    const { container } = render(<ViewRenderer viewId="all-tasks" onNavigate={noop} />);
    expect(container.querySelector("#summary-bar")).toBeInTheDocument();
  });

  it("does not render KanbanView or CalendarViewWrapper for a list view config", () => {
    loadViews([makeListView("all-tasks")]);

    const { container } = render(<ViewRenderer viewId="all-tasks" onNavigate={noop} />);
    expect(container.querySelector("#kanban-view")).not.toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Task calendar" })).not.toBeInTheDocument();
  });

  // ── Kanban view ────────────────────────────────────────────────────────────

  it("renders KanbanView for a kanban view config", () => {
    loadViews([makeKanbanView("board")]);

    const { container } = render(<ViewRenderer viewId="board" onNavigate={noop} />);
    expect(container.querySelector("#kanban-view")).toBeInTheDocument();
  });

  it("does not render TaskList or CalendarViewWrapper for a kanban view", () => {
    loadViews([makeKanbanView("board")]);

    const { container } = render(<ViewRenderer viewId="board" onNavigate={noop} />);
    expect(container.querySelector("#summary-bar")).not.toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Task calendar" })).not.toBeInTheDocument();
  });

  // ── Calendar view ──────────────────────────────────────────────────────────

  it("renders CalendarViewWrapper for a calendar view config", () => {
    loadViews([makeCalendarView("this-month")]);

    render(<ViewRenderer viewId="this-month" onNavigate={noop} />);
    expect(screen.getByRole("region", { name: "Task calendar" })).toBeInTheDocument();
  });

  it("does not render TaskList or KanbanView for a calendar view", () => {
    loadViews([makeCalendarView("this-month")]);

    const { container } = render(<ViewRenderer viewId="this-month" onNavigate={noop} />);
    expect(container.querySelector("#summary-bar")).not.toBeInTheDocument();
    expect(container.querySelector("#kanban-view")).not.toBeInTheDocument();
  });

  // ── View not found ─────────────────────────────────────────────────────────

  it("renders 'View not found' for an unknown viewId", () => {
    loadViews([]);

    render(<ViewRenderer viewId="does-not-exist" onNavigate={noop} />);
    expect(screen.getByText("View not found")).toBeInTheDocument();
  });

  it("shows a generic 'doesn't exist' message (does not reflect URL input)", () => {
    loadViews([]);

    render(<ViewRenderer viewId="my-deleted-view" onNavigate={noop} />);
    expect(screen.queryByText(/my-deleted-view/)).not.toBeInTheDocument();
    expect(screen.getByText(/doesn't exist or has been removed/)).toBeInTheDocument();
  });

  it("renders 'Go to All Tasks' button in the not-found state", () => {
    loadViews([]);

    render(<ViewRenderer viewId="stale-id" onNavigate={noop} />);
    expect(screen.getByRole("button", { name: "Go to All Tasks" })).toBeInTheDocument();
  });

  it("clicking 'Go to All Tasks' calls onNavigate with /view/all-tasks", () => {
    loadViews([]);
    const mockNavigate = vi.fn();

    render(<ViewRenderer viewId="stale-id" onNavigate={mockNavigate} />);
    screen.getByRole("button", { name: "Go to All Tasks" }).click();
    expect(mockNavigate).toHaveBeenCalledWith("/view/all-tasks");
  });

  // ── Multiple views in store ────────────────────────────────────────────────

  it("renders the correct view when store has multiple views", () => {
    loadViews([
      makeListView("all-tasks"),
      makeKanbanView("board"),
      makeCalendarView("this-month"),
    ]);

    const { container } = render(<ViewRenderer viewId="this-month" onNavigate={noop} />);
    expect(screen.getByRole("region", { name: "Task calendar" })).toBeInTheDocument();
    expect(container.querySelector("#summary-bar")).not.toBeInTheDocument();
    expect(container.querySelector("#kanban-view")).not.toBeInTheDocument();
  });
});
