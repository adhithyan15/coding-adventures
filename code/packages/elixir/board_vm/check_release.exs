# Which deliberate-panic entry points does a built NIF library carry?
#
#   elixir check_release.exs release <library>   there must be none
#   elixir check_release.exs probes  <library>   all must be there
#
# The second form is the control: run against the test build, it shows that
# these names are what the first form would find.

[mode, library] = System.argv()
built = File.read!(library)
probes = ["panic_probe", "sim_poison_probe", "serial_panic_arm", "panic probe at"]
found = Enum.filter(probes, &String.contains?(built, &1))

# A file that is not the NIF at all would pass an absence check.
unless String.contains?(built, "serial_clear_input") do
  raise "#{library} does not look like the Board VM NIF"
end

case {mode, found} do
  {"release", []} -> IO.puts("release build: no panic probes")
  {"probes", ^probes} -> IO.puts("control: the test build has every panic probe")
  _ -> raise "#{mode} check failed: #{library} carries #{inspect(found)}"
end
