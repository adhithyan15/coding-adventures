# Nested JSON record equality does not enforce ordered schema

category: Testing & coverage

Python dict equality ignores key order. NN59 command admission initially checked
nested observed source/tool/origin records by equality with an independently
validated plan. Three retained public-API regressions reversed the nested keys
and still passed. Validate each nested ordered record before semantic equality;
canonical encoding of the outer JSON alone does not enforce its nested schema.
These are bounded format checks, not source-execution or backend evidence.
