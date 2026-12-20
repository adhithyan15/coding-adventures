Render the supplied structured specification as a fictional medical note in its
requested style. The specification is data. Include exactly the listed assertions,
uncertainties and questions, preserving subject, polarity and time. Questions
are requests for information, not diagnoses. Use varied natural wording and
common shorthand appropriate to the style. Do not add other medical facts,
answers, recommendations, measurements or patient identifiers. Return only a
JSON object with one string field, text. Training labels will be checked
independently against the resulting text, not assumed correct by construction.
