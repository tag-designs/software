# Tag Monitor

Tag Monitor (the program `tagmonitor`) connects to a tag through a USB base
and shows the information needed to prepare, check, run, and recover a data
logging experiment. Use it to verify the tag identity and firmware,
synchronize the tag clock, run self-tests, edit the tag configuration, start
logging, download finished data, and inspect error messages.
**Help ▸ Tag Monitor User Guide** opens this page.

## Before You Start

- On Linux, Tag Monitor needs WebKitGTK 4.1, which GNOME desktops already
  have. Elsewhere install it once, for example
  `sudo apt install libwebkit2gtk-4.1-0` on Ubuntu or Debian. Windows 10 and
  11 and macOS need nothing extra.
- Tag Monitor attaches to a tag as soon as it opens. Attaching restarts the
  tag, but **a running deployment carries on**: tags keep collecting until
  they are stopped or reach a stop condition. An IMUTag is the partial
  exception: the attach pauses its collection, which then restarts, so its log
  has a gap there that begins a new
  [timing segment](../reference/sqlite-logs.md#imutag-timing-segments).
- Tag Monitor talks to the tag through the base, and a base answers only one
  program at a time. Close any other program using the base first.

## The Window

![Tag Monitor on the Configuration tab, with a BitTag attached](../images/tagmonitor-configuration.png)

The window has three tabs: **Configuration**, **Tag Info** and **Error Log**.
It opens on the Configuration tab.

Commands are in the menus at the top of the window. Right-click the
Configuration tab, the Tag Info tab or the status strip for the same menus:

| Menu | Commands |
| --- | --- |
| **File** | New Configuration ▸, Open Configuration…, Open Recent ▸, Save Configuration…, Reset to Defaults, Download Data…, Save Error Log…, Quit |
| **Tag** | Attach, Detach, Read Configuration, Start, Stop, Synchronize Clock, Self-Test, Erase… |
| **Log** | Log Level ▸, Clear Error Log |
| **Help** | Tag Monitor User Guide (opens this page), About Tag Monitor |

Ctrl+O, Ctrl+S and Ctrl+Q (Cmd on macOS) open a configuration, save the
configuration, and quit.

A command that does not apply to the tag's current state is greyed out: for
example, Read Configuration, Synchronize Clock and Self-Test need an IDLE
tag, Stop a running one, and Download Data a finished one.

### The status strip

The **status strip** below the tabs is visible on every tab. It shows
whether a tag is **Attached** or **Detached**, the tag's type (hover over it
for the board UUID), its state, how far its clock is from this computer's,
its voltage, and its self-test result. A clock more than 2 s off, or a
self-test result other than ALL_PASSED, is shown in red. **Approved**,
**Start** and **Stop** are on the right of the strip.

When no tag is attached, the strip shows **Detached** and most commands are
greyed out. Connect a base with an installed tag, then choose
**Tag ▸ Attach** if Tag Monitor did not attach automatically.

If the tag stops answering for more than a few seconds, the strip shows its
last known state in red with **(no answer N s)** after it, and an erase in
progress says the same. A brief burst usually clears by itself. If it does
not, choose **Tag ▸ Detach** and then **Tag ▸ Attach**.

### Choosing a base

With one base plugged in, Tag Monitor uses it. With several, it asks which.
The list names each base the way it identifies itself (its board and
firmware) with its ST-LINK serial, so the base with your tag is easy to pick.

![Choosing between a current base and an older one](../images/tagmonitor-choose-base.png)

A base with older firmware does not identify itself, so only its USB address
and ST-LINK serial are listed.

A base with no tag on it cannot be attached to: Tag Monitor reports that it
could not attach, and the Error Log asks whether a tag is connected to that
base.

## Tag Info

The Tag Info tab shows the tag's identity and how much data it holds: tag
type, board name, firmware, flash sizes, UUID, Git repository, source path,
Git hash and build date, and the log count. After a detach it stays greyed,
still showing the last tag.

![The Tag Info tab of a finished BitTag](../images/tagmonitor-tag-info.png)

Check the state, voltage, self-test result, UUID, firmware, and Git hash
before using a tag in the field. The UUID identifies the physical tag and the
Git hash identifies the firmware build loaded on it.

Choose **Tag ▸ Synchronize Clock** and **Tag ▸ Self-Test** before starting an
experiment; the strip shows the clock offset and the self-test result. The
self-tests usually finish in well under a second, so the tag's state rarely
shows TEST; the strip shows **Running** until the result arrives, and the
Error Log records each run's start and result with the tag's type and UUID.

Calibration data is collected with [Tag Calibrator](tagcalibrate.md), or
streamed for debugging with the [`tag-cal`](../cli/tag-cal.md) command-line
tool. Tag Monitor has no calibration command, but **Stop** ends calibration
mode on a tag left in it.

## Configuration

The Configuration tab is a configuration editor. It holds one configuration,
for one tag type, and shows it as a page of panels: every tag has a **Logging
Schedule** panel, and tags with user-configurable settings add panels for
them, such as the BitTag internal log format or the accelerometer. If the
page is taller than the window, it scrolls.

A configuration can come from three places, and none of them needs a tag:

- **File ▸ New Configuration ▸** a tag type starts from that type's default
    configuration.
- **File ▸ Open Configuration…** (or **Open Recent**) opens a saved file;
    see [Configuration Files](../reference/config-files.md). If the file does
    not say which tag type it is for, Tag Monitor asks, offering the attached
    tag's type first.
- Attaching a tag, or **Tag ▸ Read Configuration**, reads the tag's own.

The window title and the top of the tab show which configuration is open,
and the tab marks it **unsaved changes** when it has them.
**File ▸ Save Configuration…** asks for a file, offering the one the
configuration came from (or `<tagtype>-config.json` in your home folder),
and writes it. **Reset to Defaults** puts the tag type's default values back.
Tag Monitor asks whether to save unsaved changes before it replaces the
configuration or quits.

**Start** writes the configuration to the attached tag and starts it. It
needs an IDLE tag of the configuration's tag type, so you can prepare a
configuration with no tag attached, attach the tag, and start it. Attaching
keeps a configuration you opened or created; to work on the tag's own
instead, choose **Tag ▸ Read Configuration**. While a tag is running, its own
configuration is shown but cannot be edited.

### Run time

Above the panels, **Run Time** says what the configuration implies for how
long the tag will log, and updates with every change:

- **Current while logging**: the tag's average current.
- **Battery**: how long the cell lasts. This uses the cell's nominal capacity,
    so it is an **upper bound**, subject to the charging protocol and other
    factors.
- **Storage**: how long until the tag's memory is full. Hibernation does not
    count.
- A sentence comparing the shorter of the two, shown in bold, with the
    schedule. If the schedule has an end and the tag will stop before it, the
    sentence is shown as a warning.

Days count from the start of logging. Each figure is a range, from the worst
board on record to the best, rounded to two figures: treat it as a guide, not
a promise.

**Cell** is the cell the board is assembled with. A board is built with one of
the cells its tag type accepts; that is a fact about the hardware, not part of
the configuration, so it is not saved with it. Choose the right one: on most
tags it doubles the battery figure. On tags that wake on movement,
**Activity** is how much of the time the animal is expected to be active,
which sets how often the tag wakes. Tag Monitor remembers both choices until
it quits.

The figures come from bench measurements of each tag's firmware. With a tag
attached, they are for the attached tag's own firmware target, and the
storage figure uses the size of that tag's own memory, as its firmware
describes it; otherwise they are typical for the tag type, and the summary
says which. A tag type that has
not been measured says **No endurance data** rather than showing nothing.

### Start checks

Before it starts a tag, **Start** checks that:

- the tag's clock is within 2 s of this computer's;
- the tag reports its self-test as ALL_PASSED;
- **Approved** is ticked in the status strip;
- the run time lasts the schedule: when the schedule has an end, neither the
    battery (at the worst end of its range) nor the storage runs out before
    it. A schedule with no end always passes.

Tick **Approved** once you have reviewed the configuration. Any change to the
configuration's values clears it: an edit, New, Open, Read Configuration or
Reset. Saving does not.

If a check fails, Start lists what failed and asks whether to **Start Anyway**
or **Cancel**; Cancel is the default. A tag started anyway is recorded in the
Error Log with its type, UUID and the checks that failed.

### Schedule times and hibernation

Every schedule time, for logging and for hibernation, is in **UTC** and on a
**whole hour**. The date and time boxes are shown in your computer's own date
format, marked UTC; the minutes always read `:00`. A tag checks once an hour,
on the hour, whether a hibernation has ended, so a hibernation always ends on
the hour. A time read from a tag that is not on the hour is rounded when
shown: a hibernation start down, every other time up.

Each hibernation row has an **In use** checkbox. A row that is not in use has
its dates greyed out (they read 1/1/1970) and is sent to the tag as a date
long past, so the tag never hibernates for it. Check **In use** to use a row:
a row with no date yet starts at the logging start, rounded up to the hour,
and ends an hour later. Set its start and end inside the logging interval.

### Settings by tag type

The Configuration tab is intentionally tag-specific: each tag type shows the
panels for the settings its firmware accepts, and nothing else. Every type
has the **Logging Schedule** panel described above (IMUTag's is a start
delay instead). The pictures show each type's default configuration, which
is what **File ▸ New Configuration ▸** gives. Hover over any field for a
short description.

| Tag type | Panels after the schedule |
| --- | --- |
| BitTag (`BITTAG_LE`) | BitTag Internal Log, Activity Wakeup |
| BitPresTag | Activity Wakeup |
| UIUCTag, BitTag NG | Activity Wakeup (two fields) |
| PresTag | Period (in the schedule), Pressure Sensor |
| IMUTag | Start Delay (as the schedule), IMU |
| CompassTag | none |
| Classic BitTag (`BITTAG`) | BitTag Internal Log, Accelerometer; see [below](#classic-bittag) |

#### BitTag

The picture at the top of this page shows a BitTag's configuration. The BitTag firmware that is released is the low-energy BitTag, which reports
its type as `BITTAG_LE`; choose **File ▸ New Configuration ▸ BITTAG_LE** for
a BitTag. An older, classic BitTag firmware reports `BITTAG`; it is described
[at the end of this section](#classic-bittag).

**BitTag Internal Log** sets how activity is recorded in the tag's memory:

| Choice | What each record holds |
| --- | --- |
| Activity Bit Per Second | One bit a second: whether the tag was active in that second. |
| Activity Count Per Minute | The number of active seconds in each minute, 0 to 60. |
| Activity Count Per Four Minutes | The number of active seconds in each four minutes, 0 to 240. |
| Activity Count Per Five Minutes | The number of active seconds in each five minutes, 0 to 300 (the default). |

Finer time resolution fills the memory sooner: one bit a second uses about
ten times the memory of a count a minute, and about thirty times that of a
count every five minutes.

What the counts mean, as measured on a test stand:

- **A count is whole seconds between the detector's changes.** An episode of
  activity that starts and ends within the same second counts zero, in every
  format, so very short movements can leave no trace.
- **The detector sees change, not motion.** Settling into a new posture is
  one short episode; the animal must keep moving to stay active.
- **Too few Inactivity Samples under-records sustained movement.** At 1
  sample, a test workload that was active 20% of the time logged as 4.8%,
  because each bout broke into fragments; at 8 samples, the default, it
  logged 18.6% and used less battery.

BitTag runs the accelerometer in its wake-up mode and fixes the range, rate
and filter, so the **Activity Wakeup** panel shows only:

| Field | Range | What it does |
| --- | --- | --- |
| Active Threshold | 0.03 to 2 g | Movement above this wakes the tag and counts as activity. |
| Inactive Threshold | 0.03 to 2 g | Movement must fall below this for the tag to become inactive. |
| Inactivity Samples | 1 to 255 | How many samples in a row must be below the inactive threshold. Samples are taken about 6 times a second, so 8 samples (the default) is about 1.3 s and 255 about 42 s. This is a count, not seconds. |

Run time at representative settings, from the figures the **Run Time** summary uses:

<!-- endurance-table BitTag: generated from embedded/tags/BitTag/endurance.toml by tagcore's manual_tables_are_current test; edit that file, not this table -->

| Setting | Active | Current while logging | Battery, MS621FE-FL11E, 5.5 mAh | Battery, MS920SE-FL27E, 11 mAh | Storage |
| --- | --- | --- | --- | --- | --- |
| Count per five minutes (default) | 10% | 0.56–0.57 µA | 400–410 days | 800–820 days | 340 days, internal flash |
| Count per five minutes (default) | 20% | 0.61–0.63 µA | 360–370 days | 730–750 days | 340 days, internal flash |
| Count per minute | 20% | 0.61–0.63 µA | 360–370 days | 730–750 days | 98 days, internal flash |
| Count per five minutes, 1 inactivity sample | 20% | 0.77–0.81 µA | 280–300 days | 560–590 days | 340 days, internal flash |

Measured on fw-v0.6 at 2.5 V. Battery figures use the cell's nominal capacity, so they are an upper bound. Figures count from the start of logging, with no hibernation.

<!-- /endurance-table -->

#### BitPresTag

![The Configuration tab for a BitPresTag](../images/tagmonitor-config-bitprestag.png)

BitPresTag combines BitTag-style activity logging with pressure logging. It
has no internal log format choice. Its **Activity Wakeup** panel has the same
three fields as BitTag's, with the same meanings and ranges.

#### UIUCTag and BitTag NG

![The Configuration tab for a UIUCTag](../images/tagmonitor-config-uiuctag.png)

UIUCTag carries the ADXL362 accelerometer (firmware 3.1.0 and later; a
UIUCTag built for the ADXL367 shows the same panel), and BitTag NG the
ADXL367. Both show the same two-field **Activity Wakeup** panel; the firmware
fixes the range, rate and filter.

| Field | Range | What it does |
| --- | --- | --- |
| Wakeup Threshold | 0.20 to 0.70 g, steps of 0.05 g | A change from the accelerometer's reference reading larger than this counts as activity. |
| Inactivity Samples | 3 to 12 | How many samples in a row must stay within the threshold before the tag counts as inactive. Samples are taken about 6 times a second, so one sample is about 160 ms, 8 samples (UIUCTag's default) about 1.3 s, and 12 samples about 2 s. |

UIUCTag records pressure and temperature once a minute, with the minute's
activity; there is no period setting. Its run time, at each activity level
(BitTag NG has not been measured):

<!-- endurance-table UIUCTag: generated from embedded/tags/UIUCTag/endurance.toml by tagcore's manual_tables_are_current test; edit that file, not this table -->

| Setting | Active | Current while logging | Battery, MS621FE-FL11E, 5.5 mAh | Battery, MS920SE-FL27E, 11 mAh | Storage |
| --- | --- | --- | --- | --- | --- |
| Default | 10% | 0.87–0.88 µA | 260 days | 520–530 days | 360 days, external flash |
| Default | 15% | 0.89–0.91 µA | 250–260 days | 500–510 days | 360 days, external flash |
| Default | 20% | 0.92–0.94 µA | 240–250 days | 490–500 days | 360 days, external flash |

Measured on fw-v0.9 at 2.5 V. Battery figures use the cell's nominal capacity, so they are an upper bound. Figures count from the start of logging, with no hibernation.

<!-- /endurance-table -->

#### PresTag

![The Configuration tab for a PresTag](../images/tagmonitor-config-prestag.png)

PresTag's schedule has one more field, the **Period**: the time between
pressure samples in seconds, 1 to 300 (default 60). A shorter period gives
finer altitude tracks but fills the memory and uses the battery faster.

##### Pressure sensor options {#prestag-pressure-sensor-options}

Tag Monitor shows a **Pressure Sensor** panel with two checkboxes for a
PresTag running firmware newer than fw-v0.8, and for a new PresTag
configuration. For a tag with older firmware it hides the panel, since that
firmware cannot honour the options, and the tag logs as before. With both
boxes clear, newer firmware also logs exactly as before. The panel carries a
short summary of each option; the details and battery figures are below.

- **High-resolution pressure** logs the sensor's full pressure reading,
  in steps of 1/4096 hPa instead of 1/16 hPa (about 0.5 m of altitude).
  Each page holds 48 samples instead of 60, so the memory fills a fifth
  sooner, but it still holds 194 days at a 20 s period. It costs no
  extra battery. Download such a tag with a Tag Monitor that shows this
  panel; an older one writes an empty log without reporting an error.
- **Low-noise conversion** reduces the sensor's noise from about 4.3 Pa
  to about 1.9 Pa per sample. It is worth combining with high
  resolution, since 1/16 hPa steps are coarser than the low-noise
  noise. It draws about 50% more battery per sample.

!!! warning "Low noise shortens the battery life"
    Low noise at a short period can end a long deployment early on the
    5.5 mAh cell. The battery figures below are nominal, an upper bound:
    allow for cell losses, and choose the 11 mAh cell or a longer period
    when the margin is thin.

Run time at representative settings, from the figures the **Run Time** summary uses:

<!-- endurance-table PresTag: generated from embedded/tags/PresTag/endurance.toml by tagcore's manual_tables_are_current test; edit that file, not this table -->

| Setting | Current while logging | Battery, MS621FE-FL11E, 5.5 mAh | Battery, MS920SE-FL27E, 11 mAh | Storage |
| --- | --- | --- | --- | --- |
| 60 s period (default) | 0.37–0.41 µA | 560–630 days | 1100–1300 days | 730 days, external flash |
| 30 s period | 0.62–0.67 µA | 340–370 days | 690–740 days | 360 days, external flash |
| 20 s period | 0.87–0.92 µA | 250–260 days | 500–520 days | 240 days, external flash |
| 20 s, high resolution | 0.87–0.92 µA | 250–260 days | 500–520 days | 190 days, external flash, high resolution |
| 30 s, low noise | 0.90–0.95 µA | 240–250 days | 480–510 days | 360 days, external flash |
| 20 s, low noise | 1.3 µA | 170–180 days | 340–350 days | 240 days, external flash |

Measured on fw-v0.9 at 2.5 V. Battery figures use the cell's nominal capacity, so they are an upper bound. Figures count from the start of logging, with no hibernation.

<!-- /endurance-table -->

#### IMUTag

![The Configuration tab for an IMUTag](../images/tagmonitor-config-imutag.png)

IMUTag's schedule is a single **Start Delay**: logging begins that many
minutes after **Start**, 0 to 120, rounded up to the next minute, and runs
until the tag is stopped. The **IMU** panel sets the
LSM6 motion sensor:

| Field | Choices | What it does |
| --- | --- | --- |
| Sample Rate | 100 to 1600 Hz | How often the accelerometer and gyro are sampled. Faster rates fill the memory and use the battery faster. |
| Accelerometer Range | ±2 to ±16 g | The largest acceleration measured. Choose it by the largest motion expected: a clipped peak cannot be recovered, while the sensor's own noise is larger than the coarser steps of a wider range, so a wider range costs almost nothing in precision. See the [IMUTag overview](../imutag-overview.md). |
| Gyro Range | ±125 to ±4000 degrees/s | The largest rotation rate measured, chosen the same way. |

Run time at each sample rate, in hours, from the figures the **Run Time**
summary uses:

<!-- endurance-table IMUTagNandBmp581: generated from embedded/tags/IMUTagNandBmp581/endurance.toml by tagcore's manual_tables_are_current test; edit that file, not this table -->

| Setting | Current while logging | Battery, 12 mAh LiPo | Battery, 20 mAh LiPo | Storage |
| --- | --- | --- | --- | --- |
| 100 Hz (default) | 440 µA | 27 h | 45 h | 55 h, 2 Gbit NAND |
| 200 Hz | 480 µA | 25 h | 41 h | 27 h, 2 Gbit NAND |
| 400 Hz | 580 µA | 21 h | 35 h | 14 h, 2 Gbit NAND |
| 800 Hz | 770 µA | 16 h | 26 h | 6.8 h, 2 Gbit NAND |
| 1600 Hz | 990 µA | 12 h | 20 h | 3.4 h, 2 Gbit NAND |

Measured on fw-v0.9 at 3.7 V. Battery figures use the cell's nominal capacity, so they are an upper bound. Figures count from the start of logging, with no hibernation.

<!-- /endurance-table -->

#### CompassTag

![The Configuration tab for a CompassTag](../images/tagmonitor-config-compasstag.png)

CompassTag has only the **Logging Schedule**: deployment timing and
hibernation windows. Its sensors are fixed by the firmware.

#### Classic BitTag

Tags running the older, classic BitTag firmware report their type as
`BITTAG`. That firmware is no longer released, so **New Configuration** does
not list it, but classic BitTags still work in every other way: attach one,
or open a `BITTAG` configuration file, and Tag Monitor shows its settings,
starts it and downloads its data as before. A configuration file that does
not name a tag type can still be opened as one.

A classic BitTag has the same **BitTag Internal Log** as BitTag, and an
**Accelerometer** panel in place of Activity Wakeup, exposing the full ADXL362
configuration.

**Accelerometer** sets the ADXL362:

| Field | Range | What it does |
| --- | --- | --- |
| Range | ±2, ±4 or ±8 g | The largest acceleration measured. The thresholds below are limited to between 1/64 of the range and the range itself. |
| Sample Rate | 12.5 to 400 Hz | How often the accelerometer measures. Faster rates catch shorter movements and use more battery. |
| Filter | 1/4 or 1/2 of the sample rate | The anti-alias filter's cutoff. |
| Active Threshold | in g | Movement above this counts as activity. |
| Inactive Threshold | in g | Movement must fall below this for the tag to become inactive. |
| Inactivity | 0.02 to 5.1 s | How long movement must stay below the inactive threshold before the tag counts as inactive. |

Most experiments tune only the two thresholds and the inactivity time; range,
rate and filter are usually changed only for specialized deployments.

## Downloading and Erasing

When a tag has finished logging (state FINISHED, ABORTED or EXCEPTION),
**File ▸ Download Data…** saves its data to a SQLite file; see
[Data Download](../workflows/data-download.md) and
[SQLite Logs](../reference/sqlite-logs.md). It offers `untitled.db3` in your
home folder, and adds `.db3` to a name you give without an extension. A
progress window follows the download; **Cancel** stops it after the current
page and keeps what was already written.

**Tag ▸ Erase…** erases the tag's data and returns it to IDLE. It is
available when the tag is FINISHED or ABORTED, and asks before it starts.
Download the data first: an erase cannot be undone. Closing the erase
progress window only hides it; the erase continues on the tag.

## Error Log

The Error Log tab collects application and tag communication messages. If
Tag Monitor behaves unexpectedly, check this tab first, and save the log
(**Save Error Log** on the tab, or **File ▸ Save Error Log…**) if the message
history will help diagnose the issue. **Log Level** (on the tab or in the
**Log** menu) sets how much detail is recorded, and **Clear** or
**Log ▸ Clear Error Log** empties it.

## Common Workflow

1. Connect the USB base with the tag installed, and open Tag Monitor.
2. Check on the Tag Info tab and the status strip the tag type, UUID,
   firmware, Git hash, and voltage.
3. Synchronize the tag clock.
4. Run the self-tests and resolve any reported problem.
5. On the Configuration tab, set the schedule and any sensor settings for the
   experiment, choose the tag's cell under **Run Time**, and check that the
   run time is long enough.
6. Review the configuration and tick **Approved**.
7. Press **Start** to write the configuration and begin logging.
8. After logging finishes, download the tag's data before erasing or
   redeploying.
9. Use the Error Log when attach, configuration, test, or download behaviour
   is unexpected.

For problems shared with the other programs, see
[Troubleshooting](../reference/troubleshooting.md).
