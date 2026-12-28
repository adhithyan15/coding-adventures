/* BVM21: the `bvmbench` library. See jswrap_bvmbench.c. */
#ifndef JSWRAP_BVMBENCH_H
#define JSWRAP_BVMBENCH_H
#include <stddef.h>
#include "jsvar.h"

void jswrap_bvmbench_gpio_open(JsVar *pin, JsVar *mode);
void jswrap_bvmbench_gpio_write(JsVar *pin, JsVar *level);
JsVar *jswrap_bvmbench_gpio_read(JsVar *pin);
void jswrap_bvmbench_gpio_close(JsVar *pin);
void jswrap_bvmbench_sleep_ms(JsVar *ms);
JsVar *jswrap_bvmbench_now_ms(void);
void jswrap_bvmbench_serve(JsVar *workload, JsVar *name, JsVar *variant);

/* For the port's boot chunk: where the served workload's source lives
   ("ram" or "flash") and whether Espruino pretokenised it, read from the
   function itself, so a run cannot claim a variant it did not measure. */
void bvmbench_code_info(const char **where, int *tokenised);

#endif
