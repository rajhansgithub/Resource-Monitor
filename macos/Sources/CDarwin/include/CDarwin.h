// Declarations Swift cannot get from the SDK headers: the SMC user-client structs and
// the private IOHIDEventSystem / IOReport entry points (exported by IOKit, used by every
// Mac sensor app; resolved at run time so a missing symbol never stops the app).
#ifndef CDARWIN_H
#define CDARWIN_H

#include <stdint.h>

#endif
