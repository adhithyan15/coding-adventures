// BVM21 toggle: open pin 2 as an output, write it 500 times, alternating,
// close it. Mirrors handwritten/toggle.c and the MicroPython workload: write
// n = 500..1, high when n is even.
//
// The hooks are bound to variables once, as the MicroPython sources import
// them by name, so a call costs a variable lookup and not a property search
// on the library.
var gpio_open = require("bvmbench").gpio_open;
var gpio_write = require("bvmbench").gpio_write;
var gpio_close = require("bvmbench").gpio_close;

function workload() {
  gpio_open(2, 1);
  for (var n = 500; n != 0; n--) {
    gpio_write(2, n % 2 == 0);
  }
  gpio_close(2);
}

// The same body with Espruino's "ram" directive: its code is kept in RAM
// with reserved words stored as single tokens ("pretokenised").
function workload_ram() {
  "ram";
  gpio_open(2, 1);
  for (var n = 500; n != 0; n--) {
    gpio_write(2, n % 2 == 0);
  }
  gpio_close(2);
}
