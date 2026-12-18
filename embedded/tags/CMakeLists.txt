cmake_minimum_required(VERSION 3.15)

#add_subdirectory(AccelTag)
#add_subdirectory(AccelTagNG)
#add_subdirectory(BitTagv5)
add_subdirectory(BitTag)
#add_subdirectory(BitTag-legacy)       # retired: does not build against the current core
add_subdirectory(PresTag)
add_subdirectory(PresTagRaw)
#add_subdirectory(BitPresTag)          # obsolete: replaced by UIUCTag
#add_subdirectory(BitPresTagMX25R)     # obsolete: replaced by UIUCTag
#add_subdirectory(PresTagBreakout)
#add_subdirectory(PresTagBMPBreakout)
#add_subdirectory(BreakoutDownloadTest)
add_subdirectory(BitTagNG)
#add_subdirectory(BitTagNG-lis2du12)
add_subdirectory(CompassTag)
add_subdirectory(CompassTagAT25Breakout)
add_subdirectory(CompassTagAT25)
#add_subdirectory(CompassTag-debug)
add_subdirectory(IMUTagNand)
add_subdirectory(IMUTagNandBmp581)
add_subdirectory(stop1test)
#add_subdirectory(LuxTag)
#add_subdirectory(NucleoTag)
#add_subdirectory(BitTagNG-proto)

add_subdirectory(UIUCTag)
add_subdirectory(UIUCadxl367)
