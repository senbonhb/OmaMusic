# Vendored crates

`cpal/` is crates.io `cpal 0.18.2` with one change in `src/host/pipewire/device.rs`:
output streams set `node.rate = 1/<sample_rate>`. Without it PipeWire keeps the
graph at its current rate and resamples, even when `clock.allowed-rates` permits
a switch. Search for "OmaMusic patch". Drop this once cpal can set the property.
Upstream's examples, CI files and project docs are left out.
