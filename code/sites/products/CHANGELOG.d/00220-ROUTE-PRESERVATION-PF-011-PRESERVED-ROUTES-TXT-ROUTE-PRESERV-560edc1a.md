- Route preservation (PF-011): `preserved-routes.txt` + `route-preservation.ts`. The deploy dry-run plan must touch only `products/` (no updates or deletes elsewhere, 0 deletes, 0 failures) and, after a real deploy, `deploy-products.yml` `curl -sfI`s every preserved route and fails on any non-2xx.

### Notes

