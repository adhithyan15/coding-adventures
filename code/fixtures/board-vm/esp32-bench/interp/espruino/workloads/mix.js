// BVM21 mix: 256 rounds of read pin 4, update a 32-bit linear congruential
// state with the level, write its top bit to pin 2; return the state.
// Mirrors handwritten/mix.c.
//
// Espruino has no Math.imul. Its integers are 32 bits, and an integer
// product that overflows becomes a double, exact here (below 2^53), so
// "| 0" keeps the low 32 bits of the exact result, as C's arithmetic does.
// The shift is logical (>>>), and ">>> 0" returns the state as unsigned.
var gpio_open = require("bvmbench").gpio_open;
var gpio_read = require("bvmbench").gpio_read;
var gpio_write = require("bvmbench").gpio_write;
var gpio_close = require("bvmbench").gpio_close;

function workload() {
  gpio_open(2, 1);
  gpio_open(4, 2);
  var state = 0x12345678;
  for (var i = 0; i < 256; i++) {
    var level = gpio_read(4);
    state = (state * 1664525 + 1013904223 + level) | 0;
    state ^= state >>> 13;
    gpio_write(2, state >>> 31);
  }
  gpio_write(2, 0);
  gpio_close(2);
  gpio_close(4);
  return state >>> 0;
}

// The same body with Espruino's "ram" directive: its code is kept in RAM
// with reserved words stored as single tokens ("pretokenised").
function workload_ram() {
  "ram";
  gpio_open(2, 1);
  gpio_open(4, 2);
  var state = 0x12345678;
  for (var i = 0; i < 256; i++) {
    var level = gpio_read(4);
    state = (state * 1664525 + 1013904223 + level) | 0;
    state ^= state >>> 13;
    gpio_write(2, state >>> 31);
  }
  gpio_write(2, 0);
  gpio_close(2);
  gpio_close(4);
  return state >>> 0;
}
