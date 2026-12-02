/**
 * @file accel_adxl362.c
 * @brief UIUCTag accelerometer: ADXL362 wake-mode activity detection.
 * @author tag firmware authors
 * @date 2026-11-27
 *
 * @details initDataCollection() for boards fitted with an ADXL362, which is
 *          what the UIUCTag prototypes carry. The ADXL367 version, for the
 *          UIUCadxl367 target, is accel_adxl367.c; project.mk compiles one or
 *          the other. The two parts are pin compatible, so the board, its
 *          USART2 binding and the INT1 wake line are the same for both.
 *
 *          Both files read the same stored configuration, so the host sees
 *          one UIUCTag configuration whichever part is fitted:
 *          - the activity threshold, @c sconfig.adxl_act_thresh_cnt, is in mg
 *            (config.c clamps it to 200..700 mg);
 *          - inactivity is @c sconfig.adxl_inactive_samples samples at the
 *            wake-up rate (config.c clamps it to 3..12).
 *
 *          The two parts differ in how inactivity is judged. The ADXL367
 *          build uses a fixed 1100 mg absolute threshold. The ADXL362 cannot:
 *          its datasheet allows a 0 g offset of up to +/-150 mg (X, Y) and
 *          +/-250 mg (Z) plus a 10% sensitivity error, so the axis carrying
 *          gravity can read well over 1100 mg at rest. So this file uses BitTag's
 *          configuration: activity and inactivity both referenced to the
 *          resting attitude, in loop mode (ACT_INACT_CTL 0x3F), with the
 *          inactivity threshold equal to the activity threshold, as BitTag's
 *          defaults have it. The stored configuration has no separate
 *          inactivity threshold, so none is added; config.c reports the
 *          activity threshold as the inactivity one for this build.
 *
 *          The register sequence is BitTag's adxl362_init() (standby,
 *          FILTER_CTL at +/-4 g / quarter bandwidth / 50 Hz, the driver's
 *          activity and inactivity setup helpers, ACT_INACT_CTL 0x3F, AWAKE
 *          on INT2, wake-up measurement), so the part runs exactly as on a
 *          BitTag. At
 *          +/-4 g the threshold registers count 2 mg per LSB, so the stored mg
 *          are halved. In wake-up mode the ADXL362 samples about 6 times a
 *          second, so an inactivity count means about the same time as on the
 *          ADXL367's 6.25 Hz.
 *
 * @note    The ADXL362 sits on USART2 in synchronous 4-wire SPI mode; the
 *          binding lives in devices.c, so this file is transport-agnostic.
 *
 * @see     ../design/data-collection.md
 */

#include "hal.h"
#include <stdbool.h>

#include "tag.pb.h"
#include "config.h"
#include "devices.h"
#include "sensors.h"

#include "ADXL362.h"

/*
 * BitTag's ADXL362 configuration (BitTag/src/bt_state_run.c adxl362_init(),
 * BitTag/src/bt_config.c), reproduced step for step, including AWAKE on
 * INT2: the UIUCTag schematic wires ADXL362 pin 9 (INT2) to PA0/WKUP1 and
 * leaves INT1 (pin 11) unconnected.
 */
/** FILTER_CTL: BitTag's +/-4 g, quarter-bandwidth filter, 50 Hz. */
#define UIUCTAG_ADXL_FILTER_CTL                                              \
  (ADXL362_FILTER_CTL_RANGE(ADXL362_RANGE_4G) | ADXL362_FILTER_CTL_HALF_BW | \
   ADXL362_FILTER_CTL_ODR(ADXL362_ODR_50_HZ))
/** mg per threshold LSB at +/-4 g. */
#define UIUCTAG_ADXL_MG_PER_LSB 2U
/** Activity time in samples, as BitTag; ignored in wake-up mode. */
#define UIUCTAG_ADXL_ACT_COUNT 2
/** ACT_INACT_CTL: loop mode, activity and inactivity both referenced. */
#define UIUCTAG_ADXL_ACT_INACT_CTL 0x3F

_Static_assert(UIUCTAG_ADXL_ACT_INACT_CTL ==
                   (ADXL362_ACT_INACT_CTL_LINKLOOP(ADXL362_MODE_LOOP) |
                    ADXL362_ACT_INACT_CTL_INACT_REF |
                    ADXL362_ACT_INACT_CTL_INACT_EN |
                    ADXL362_ACT_INACT_CTL_ACT_REF |
                    ADXL362_ACT_INACT_CTL_ACT_EN),
               "0x3F is loop mode with referenced activity and inactivity");

/* Public API contract documented in sensors.h. */
void initDataCollection(void)
{
  const TagAdxl362Device *device = TAG_ACCEL_DEVICE;
  /* The stored threshold is in mg; the registers count 2 mg per LSB. */
  uint16_t thresh = (uint16_t)(sconfig.adxl_act_thresh_cnt /
                               UIUCTAG_ADXL_MG_PER_LSB);

  ADXL362_DeviceBegin(device);
  ADXL362_SetRegisterValueDevice(device, 0, ADXL362_REG_POWER_CTL, 1);

  ADXL362_SetRegisterValueDevice(device, UIUCTAG_ADXL_FILTER_CTL,
                                 ADXL362_REG_FILTER_CTL, 1);

  ADXL362_SetupActivityDetectionDevice(device, 1, thresh,
                                       UIUCTAG_ADXL_ACT_COUNT);
  ADXL362_SetupInactivityDetectionDevice(device, 1, thresh,
                                         sconfig.adxl_inactive_samples);

  ADXL362_SetRegisterValueDevice(device, UIUCTAG_ADXL_ACT_INACT_CTL,
                                 ADXL362_REG_ACT_INACT_CTL, 1);

  // interrupt -- AWAKE on INT2, which the board wires to WKUP1 (PA0)
  ADXL362_SetRegisterValueDevice(device, ADXL362_INTMAP2_AWAKE,
                                 ADXL362_REG_INTMAP2, 1);

  ADXL362_SetRegisterValueDevice(device,
                                 ADXL362_POWER_CTL_MEASURE(ADXL362_MEASURE_ON) |
                                     ADXL362_POWER_CTL_WAKEUP,
                                 ADXL362_REG_POWER_CTL, 1);
  ADXL362_DeviceEnd(device);
}
