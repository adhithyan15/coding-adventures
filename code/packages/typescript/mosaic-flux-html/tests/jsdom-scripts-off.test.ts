import { expect, it } from "vitest";

// Negative control for `runScripts: "outside-only"`: markup must stay inert.
// Under vitest's default ("dangerously") each of these three routes runs and
// writes its name into a data attribute. See
// lessons.d/vitest-runs-markup-scripts-in-jsdom-unless-runscripts-is-outside-only-undefined.md
it("does not run script that arrives as markup", () => {
  const host = document.createElement("div");
  document.body.append(host);
  const mark = (name: string) =>
    `document.documentElement.dataset.ran = (document.documentElement.dataset.ran || "") + "${name},"`;
  host.innerHTML = `<img src="x" onerror='${mark("img")}'><button onclick='${mark("click")}'>b</button>`;
  host.querySelector("img")!.dispatchEvent(new Event("error"));
  host.querySelector("button")!.click();
  const script = document.createElement("script");
  script.textContent = mark("script");
  host.append(script);
  expect(document.documentElement.dataset.ran).toBeUndefined();
  host.remove();
});
