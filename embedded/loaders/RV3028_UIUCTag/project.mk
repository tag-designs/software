# RV3028_UIUCTag: the read-only RV3028 register probe for the UIUCTag board.
# The source is ../common/src/rv3028_probe.c; see ../RV3028_PresTagv3/README.md.
#
# UIUCTag's board file names the RTC lines as the schematic does (RTC_SCL on
# PB6, RTC_SDA on PB7), so the probe needs no line mapping.

LOADER_BOARD_INC = ../../boards/UIUCTag/generated

LOADER_MCU_CFG_DIR = ../common/cfg/stm32l4

LOADER_COMMON_CSRC = \
       loader_clock.c \
       loader_delay.c

LOADER_CSRC = \
       rv3028_probe.c

