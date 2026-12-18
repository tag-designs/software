# First Setup

Use this page for the first-run path after installing the package.

## Install the Package

The latest release is always at
<https://github.com/tag-designs/software/releases/latest>. Its **Assets**
list has one package per kind of computer. The same page also lists firmware
releases, tagged `fw-v…`; those are for programming tags, not the desktop
tools.

| Computer | Download | Then |
| --- | --- | --- |
| Mac with Apple silicon (M1 or later), macOS 13 or newer | `Ultralight-tags-vX.Y.dmg` | Open the DMG and drag `tag_tools` to Applications. The package is signed and notarized; accept macOS's question the first time an app opens. Intel Macs are not supported. |
| Windows, 64-bit (x64) | `UltralightTags-X.Y-win64.zip` | Unblock the ZIP, then extract it (below). Install the ST-LINK driver before plugging in a base ([Connect Hardware](#connect-hardware)). |
| Linux, x86_64: Ubuntu 24.04, Debian 13 or newer | `UltralightTags-X.Y-linux-x86_64.tar.gz` | Extract it anywhere and add `tag_tools/bin` to your `PATH`. Install the udev rule ([Connect Hardware](#connect-hardware)). Tag Programmer and Tag Monitor need WebKitGTK 4.1, which GNOME desktops have. |

`X.Y` is the release number, such as `4.2.2`. The applications are Tag
Monitor, Tag Programmer, Tag Calibrate and Tag View; the command-line tools
(`tag-info`, `tag-dwnld` and the rest) are in `tag_tools/bin` on macOS and
Linux, and beside the applications in `tag_tools` on Windows. The repository's
[README](https://github.com/tag-designs/software#installing-a-macos-release)
has more on macOS and Linux installs, including older releases.

### Windows: the package is not signed

The Windows package is not code-signed, so Windows does not know who
published it. The first time you open one of its programs, Microsoft Defender
SmartScreen shows **Windows protected your PC** and names an
**Unknown publisher**. The macOS package is signed and notarized; this applies
to Windows only.

Before you open anything, check that the download is the one released. Each
file on the release page shows its SHA-256 digest beside it. In PowerShell:

```powershell
Get-FileHash .\UltralightTags-*-win64.zip -Algorithm SHA256
```

The hash printed must match the release page's digest for that file. If it
does not, delete the download and get it again.

Then either of these gets past the warning:

- **Unblock the ZIP before extracting it.** Right-click the downloaded `.zip`,
  choose **Properties**, tick **Unblock** at the bottom of the **General** tab,
  and click **OK**. Then extract it. Programs extracted from an unblocked ZIP
  open without the warning. This is the simplest choice, because it covers
  every program in the package at once.
- **Allow each program as you open it.** When the warning appears, click
  **More info**, then **Run anyway**. Windows asks once for each program.

The applications are `tagmonitor.exe`, `tagprogram.exe`, `tagcalibrate.exe`
and `tagview.exe` in the `tag_tools` folder; the command-line tools sit beside
them.

If Windows reports that **Smart App Control** blocked a program, there is no
**Run anyway**: Smart App Control refuses unsigned programs it has no
reputation for. It is set under **Windows Security > App & browser control**.
On a managed computer, ask whoever manages it.

## Connect Hardware

The tools reach a tag through its base, which the computer sees as an
ST-LINK/V2 programmer on USB.

- **Windows needs ST's ST-LINK driver.** Windows has no driver of its own for
  an ST-LINK/V2, so until it is installed no tool can see the base. Download
  **STSW-LINK009** from
  <https://www.st.com/en/development-tools/stsw-link009.html> (ST asks you to
  sign in or give an email address first), extract it, and run
  `dpinst_amd64.exe` as an administrator. Then plug in the base. Install it
  once per computer.
- **Linux needs the package's udev rule**, or every tool fails with
  `LIBUSB_ERROR_ACCESS`. Install it once, then unplug and replug the base:

  ```sh
  sudo cp tag_tools/udev/70-ultralight-tags.rules /etc/udev/rules.d/
  sudo udevadm control --reload-rules && sudo udevadm trigger
  ```

- **macOS needs nothing extra.**

Updating a base's own firmware with [base-flash](../cli/base-flash.md) puts
the base in its bootloader, which is a different USB device: on Windows it
uses the WinUSB driver Windows supplies, and the ST-LINK driver is not
involved.

## Verify Communication

Add the shortest reliable check that confirms the software can see the
hardware.

