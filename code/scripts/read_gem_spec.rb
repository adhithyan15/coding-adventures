# frozen_string_literal: true

# Print what RubyGems itself reads from a built gem, as JSON.
#
#   ruby code/scripts/read_gem_spec.rb path/to/file.gem
#
# release_artifact_manifest.py decides from this whether a gem may be pushed.
# `gem push` reads the gem with the same `Gem::Package#spec` call, so the check
# and the push cannot disagree about its name, version or metadata. Reading the
# spec loads YAML with RubyGems' safe loader; the gemspec is not evaluated.
# Standard library only, run with the runner's own Ruby.
require "json"
require "rubygems/package"

spec = Gem::Package.new(ARGV.fetch(0)).spec
puts JSON.generate(
  "name" => spec.name,
  "version" => spec.version.to_s,
  "metadata" => spec.metadata.to_h { |key, value| [key.to_s, value.to_s] }
)
