- The browser projections never shorten a form value. The text of an `option`,
  `textarea` or `output` is given whole and free; only where one of these holds
  another is the outer text charged, and past the budget it is left empty with
  a `form-value-unavailable` diagnostic. Labels share one `Arc<str>` of their
  control's id, name and type (the three `BrowserFormLabel` fields change type).
  A further `itemprop` name has a whole value or none. A form past the budget
  keeps all its controls and leaves out only the records derived from them.

