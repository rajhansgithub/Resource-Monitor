#include "CDevices.h"

#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sys/ioctl.h>
#include <sys/socket.h>
#include <sys/sockio.h>
#include <net/if.h>
#include <net/if_media.h>

#include <CoreFoundation/CoreFoundation.h>
#include <CoreFoundation/CFPlugInCOM.h>
#include <IOKit/IOKitLib.h>
#include <IOKit/IOCFPlugIn.h>

// ------------------------------------------------------------------ NVMe SMART
// Layout and UUIDs of NVMeSMARTLib's interface, as in the SDK's NVMeSMARTLibExternal.h (not public in
// every SDK) and smartmontools' os_darwin.h. Only SMARTReadData is called.

typedef struct rm_nvme_smart_interface {
    IUNKNOWN_C_GUTS;
    UInt16 version;
    UInt16 revision;
    IOReturn (*SMARTReadData)(void *interface, void *nvmeSMARTLog);
    IOReturn (*GetIdentifyData)(void *interface, void *identify, unsigned int ns);
    UInt64 reserved0;
    UInt64 reserved1;
    IOReturn (*GetLogPage)(void *interface, void *data, unsigned int logPageId, unsigned int numDWords);
    UInt64 reserved[18];
} rm_nvme_smart_interface;

#define RM_NVME_SMART_USERCLIENT_TYPE CFUUIDGetConstantUUIDWithBytes(NULL, \
    0xAA, 0x0F, 0xA6, 0xF9, 0xC2, 0xD6, 0x45, 0x7F, 0xB1, 0x0B, 0x59, 0xA1, 0x32, 0x53, 0x29, 0x2F)
#define RM_NVME_SMART_INTERFACE_ID CFUUIDGetConstantUUIDWithBytes(NULL, \
    0xCC, 0xD1, 0xDB, 0x19, 0xFD, 0x9A, 0x4D, 0xAF, 0xBF, 0x95, 0x12, 0x45, 0x4B, 0x23, 0x0A, 0xB6)

int32_t rm_nvme_smart_log(uint32_t entry, uint8_t *out, int32_t cap, int32_t *ioreturn) {
    if (ioreturn) *ioreturn = 0;
    if (out == NULL || cap < 512 || entry == 0) return 4;

    IOCFPlugInInterface **plugin = NULL;
    SInt32 score = 0;
    kern_return_t kr = IOCreatePlugInInterfaceForService((io_service_t)entry, RM_NVME_SMART_USERCLIENT_TYPE,
                                                         kIOCFPlugInInterfaceID, &plugin, &score);
    if (kr != KERN_SUCCESS || plugin == NULL || *plugin == NULL) {
        if (ioreturn) *ioreturn = (int32_t)kr;
        return 1;
    }

    rm_nvme_smart_interface **smart = NULL;
    HRESULT hr = (*plugin)->QueryInterface(plugin, CFUUIDGetUUIDBytes(RM_NVME_SMART_INTERFACE_ID), (LPVOID *)&smart);
    if (hr != S_OK || smart == NULL || *smart == NULL || (*smart)->SMARTReadData == NULL) {
        if (smart != NULL && *smart != NULL) (*smart)->Release(smart);
        IODestroyPlugInInterface(plugin);
        if (ioreturn) *ioreturn = (int32_t)hr;
        return 2;
    }

    // The log is 512 bytes; a page-sized buffer keeps a driver that writes more from hurting us.
    uint8_t *buf = calloc(1, 4096);
    if (buf == NULL) {
        (*smart)->Release(smart);
        IODestroyPlugInInterface(plugin);
        return 4;
    }
    IOReturn r = (*smart)->SMARTReadData(smart, buf);
    (*smart)->Release(smart);
    IODestroyPlugInInterface(plugin);
    if (r != kIOReturnSuccess) {
        free(buf);
        if (ioreturn) *ioreturn = (int32_t)r;
        return 3;
    }
    memcpy(out, buf, 512);
    free(buf);
    return 0;
}

// ------------------------------------------------------------------ interface media

static int rm_media_ioctl(int s, unsigned long request, struct ifmediareq *req, const char *ifname, int *list, int count) {
    memset(req, 0, sizeof *req);
    strlcpy(req->ifm_name, ifname, sizeof req->ifm_name);
    req->ifm_ulist = list;
    req->ifm_count = list ? count : 0;
    return ioctl(s, request, req);
}

int32_t rm_ifmedia(const char *ifname, int32_t *current, int32_t *active, int32_t *status, int32_t *list, int32_t cap) {
    if (ifname == NULL) return -1;
    int s = socket(AF_INET, SOCK_DGRAM, 0);
    if (s < 0) return -1;

    struct ifmediareq req;
    unsigned long request = SIOCGIFMEDIA;
#ifdef SIOCGIFXMEDIA
    if (rm_media_ioctl(s, SIOCGIFXMEDIA, &req, ifname, NULL, 0) == 0) {
        request = SIOCGIFXMEDIA;
    } else
#endif
    if (rm_media_ioctl(s, SIOCGIFMEDIA, &req, ifname, NULL, 0) != 0) {
        close(s);
        return -1;
    }

    int count = req.ifm_count;
    if (current) *current = req.ifm_current;
    if (active) *active = req.ifm_active;
    if (status) *status = req.ifm_status;

    if (count > 0 && count < 1024 && list != NULL && cap > 0) {
        int *buf = calloc((size_t)count, sizeof(int));
        if (buf != NULL) {
            if (rm_media_ioctl(s, request, &req, ifname, buf, count) == 0) {
                int n = req.ifm_count < count ? req.ifm_count : count;
                for (int i = 0; i < n && i < cap; i++) list[i] = buf[i];
            }
            free(buf);
        }
    }
    close(s);
    return count > 0 ? count : 0;
}
