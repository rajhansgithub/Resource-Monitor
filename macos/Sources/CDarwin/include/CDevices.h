// Device-page helpers (Drives, Network): calls that need C structs or COM plug-ins.
// Plain C, primitive arguments; included from CDarwin.h. Called only from the device reader's queue.
#ifndef CDEVICES_H
#define CDEVICES_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/// Reads the NVMe SMART / Health Information log page (512 bytes, NVMe spec layout) through Apple's
/// NVMeSMARTLib plug-in, as `smartctl` does, without root. `entry` is the io_registry_entry_t that has
/// "NVMe SMART Capable" = Yes (not consumed). `out` must hold at least 512 bytes.
/// Returns 0 on success, else the step that failed: 1 no plug-in, 2 no SMART interface, 3 read failed,
/// 4 bad arguments. `*ioreturn` (may be NULL) gets the IOKit / COM result of the failing step.
int32_t rm_nvme_smart_log(uint32_t entry, uint8_t *out, int32_t cap, int32_t *ioreturn);

/// Media of one network interface (SIOCGIFXMEDIA, else SIOCGIFMEDIA): current and active media words,
/// status (0x1 valid, 0x2 link up) and up to `cap` supported media words in `list`.
/// Returns how many media the interface lists (may exceed `cap`; 0 when it lists none), or -1 when the
/// interface has no media ioctl (Wi-Fi on some drivers, tunnels) or on error.
int32_t rm_ifmedia(const char *ifname, int32_t *current, int32_t *active, int32_t *status, int32_t *list, int32_t cap);

#ifdef __cplusplus
}
#endif

#endif
