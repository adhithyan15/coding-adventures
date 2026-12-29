- Fixed: `uno-r4-wifi-ejected-blink` was left out. It was linked without a
  script (an empty image), ran no constructors and checked no clock; it now
  does all three, and the tests find the images in `src/bin` instead of
  listing them (#24278, #24266).
- An unfit board blinks five short flashes; the boot clock check gives AGT0
  back as it found it, stopping it first if it was running; the image check
  refuses `.init` and `.ctors` sections.
