# Shared application code for the BitPresTag family.
#
# BitPresTag and BitPresTagMX25R are obsolete and no longer built; UIUCTag
# replaced them. UIUCTag and UIUCadxl367 still build from this family: they
# share its runtime state code, logging, tests, and ChibiOS configuration, and
# override some of its files with same-named files of their own.

BITPRESTAG_FAMILY_DIR := ../families/BitPresTag

TAG_FAMILY_INC_DIRS += $(BITPRESTAG_FAMILY_DIR)/inc
TAG_FAMILY_SRC_DIRS += $(BITPRESTAG_FAMILY_DIR)/src
TAG_FAMILY_CFG_DIRS += $(BITPRESTAG_FAMILY_DIR)/cfg

ALLCSRC += \
       $(BITPRESTAG_FAMILY_DIR)/src/config.c \
       $(BITPRESTAG_FAMILY_DIR)/src/datalog.c \
       $(BITPRESTAG_FAMILY_DIR)/src/devices.c \
       $(BITPRESTAG_FAMILY_DIR)/src/state_run.c
