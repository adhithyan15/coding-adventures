// BVM21 pulse: five pulses on pin 2, 100 ms high and 200 ms low, through the
// bench's sleep hook. Mirrors handwritten/pulse.c.
var gpio_open = require("bvmbench").gpio_open;
var gpio_write = require("bvmbench").gpio_write;
var gpio_close = require("bvmbench").gpio_close;
var sleep_ms = require("bvmbench").sleep_ms;

function workload() {
  gpio_open(2, 1);
  for (var i = 0; i < 5; i++) {
    gpio_write(2, 1);
    sleep_ms(100);
    gpio_write(2, 0);
    sleep_ms(200);
  }
  gpio_close(2);
}

// The same body with Espruino's "ram" directive: its code is kept in RAM
// with reserved words stored as single tokens ("pretokenised").
function workload_ram() {
  "ram";
  gpio_open(2, 1);
  for (var i = 0; i < 5; i++) {
    gpio_write(2, 1);
    sleep_ms(100);
    gpio_write(2, 0);
    sleep_ms(200);
  }
  gpio_close(2);
}
