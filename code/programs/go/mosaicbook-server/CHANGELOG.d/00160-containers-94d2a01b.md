### Added: Kernel entries for Column, Row and Group (UI97 brick 5)

- Kernel / Column, Kernel / Row and Kernel / Group.
- The dump reader takes 128 node lines and 128 said lines per case (were 64),
  so that 100 children fit. The depth cap stays 64, now its own constant.
