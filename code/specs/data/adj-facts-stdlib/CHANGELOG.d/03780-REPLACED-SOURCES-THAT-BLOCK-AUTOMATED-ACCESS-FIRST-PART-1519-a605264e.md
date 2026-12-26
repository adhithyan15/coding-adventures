- **Replaced sources that block automated access, first part** (#15199, still open). No `trust` value
  changed.
  - `anatomy/tooth-types` and the cementum citation in `anatomy/tooth-parts` leave the NCBI page.
  - `earth-science/cloud-types` and `meteorology/precipitation-types` leave weather.gov.
  - The four `physics/energy-*` libraries with rows in this change leave eia.gov.
  - Removed for lack of a replacement sentence: `energy_form_token(mechanical, tension)`, the
    wood-fireplace and bicycle rows of `energy_conversion_example`, and the biomass and nuclear rows of
    `energy_source_class`.
  - Comments, README rows and sibling-library headers that described the old sources were updated to
    match. The `precipitation-*` sibling libraries still cite weather.gov.
