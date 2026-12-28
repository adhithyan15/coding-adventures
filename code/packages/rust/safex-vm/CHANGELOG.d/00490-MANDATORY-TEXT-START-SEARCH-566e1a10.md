# Mandatory text-start searches

A compile-time walk recognizes programs whose successful routes must first
pass StartOfText. Their search runs once at offset zero, preserving the public
search extent, iteration, split and replacement APIs. Mixed alternatives,
optional anchors and line starts remain general searches.

A failing anchored miss in a 1 MiB input used to decode all 1,048,576 characters;
it now decodes one. Regression tests compare exact usage at small and large
input sizes and protect later matches and the search APIs. This addresses the
anchored/idle benchmark anomaly, not the broader H1 speed target.
