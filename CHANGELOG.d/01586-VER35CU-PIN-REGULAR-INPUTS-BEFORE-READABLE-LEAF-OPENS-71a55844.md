### VER35CU — Pin regular inputs before readable leaf opens

Strengthen the shared Linux input boundary with O_PATH/type admission before readable opens, exact trusted current-process procfs pin/read identity and guaranteed descriptor closure. Extract unchanged bounded held-FD hashing for reuse; preserve regular-input byte/API/cap results, reject unsupported facilities and retain host/procfs/atomicity assumptions. Add harmless special-file/alias/replacement/error controls without invoking readable device operations.
