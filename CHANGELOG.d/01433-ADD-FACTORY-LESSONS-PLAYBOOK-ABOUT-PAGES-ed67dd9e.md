### Add the factory, lessons, playbook and about pages with live activity feeds

- **New routes on the products site:**
  - `/factory/` ("How it's built"): the workflow, the gates, growth and CI-time charts, the build tool → Kiln story, the supply-chain nesting dolls, and platform independence.
  - `/factory/lessons/`: lesson counts by category, generated from `lessons.d`, and a curated Top 25.
  - `/factory/playbook/`: the agentic engineering playbook.
  - `/about/`: the maintainer's page.
- **Generated activity:** `code/scripts/portfolio_activity.py` produces three feeds from git history, the backlogs, the specs and the product data:
  - "Now building": the last 14 days on main, grouped by product line, with spec and backlog IDs linked only when they exist.
  - "Recently learned": new lessons, the change that fixed each one, and any later citations.
  - Per-product "Recent activity".
- **Deploy:** the products deploy now owns `products/`, `factory/` and `about/`. It runs daily as well as on push, takes a timestamped and escaped open-PR snapshot, and the new routes are in the Lighthouse gate.
