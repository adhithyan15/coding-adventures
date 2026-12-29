### Release guard: no linked actions, and local action scripts are read

- `check_release_workflow_actions.py` refuses any symbolic link under
  `.github/actions`, so no local action can sit where the sweep does not
  look, and reads only `action.yml` and `action.yaml`. Error messages print
  one escaped line per problem. (#23745)
- A release write inside a local composite action, however nested (to ten
  levels), now marks its workflow as a release workflow. A local action that
  cannot be read, a cycle or deeper nesting is an error. (#24125)
