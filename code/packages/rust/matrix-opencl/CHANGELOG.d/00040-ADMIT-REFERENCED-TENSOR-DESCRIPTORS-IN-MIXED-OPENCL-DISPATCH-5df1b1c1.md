## Admit referenced tensor descriptors in mixed OpenCL dispatch

Mixed-runtime packets may retain unused tensor descriptors from other
devices and formats. OpenCL validates every bound or accessed tensor
against the selected device before driver work. Whole-table bounds and
structural checks still apply.
