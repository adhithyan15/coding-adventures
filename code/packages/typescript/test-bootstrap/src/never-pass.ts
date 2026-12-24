/**
 * Preload entry for the sabotage run (see sabotage.ts):
 *
 *   node --import @coding-adventures/test-bootstrap/never-pass --test ...
 *
 * `--import` modules run before any test module, in the runner and in the
 * process of every test file, so the mode is fixed before a test can touch it.
 */
import { armSabotage } from "./sabotage.js";

armSabotage("never-pass");
