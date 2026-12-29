## Unreleased: shared admission

### Changed

- The WiFi backend asks `board_vm_uno_r4::wifi_firmware` which pins and buses
  it admits and how a failed `Wire` call reads. No behaviour changes.
