// Control: a vendored second copy of an engine has no sink.
import { it } from "@coding-adventures/test-bootstrap";
import { checkProperty, connected } from "../vendor/pbt.mjs";

it("vendored", () => {
  if (connected()) throw new Error("the vendored copy is connected");
  checkProperty(() => true);
});
