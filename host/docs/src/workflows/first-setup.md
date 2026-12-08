# First Setup

Use this page for the first-run path after installing the package.

## Install the Package

1. Download the package for your platform.
2. Install or extract the package.
3. Open the host tools folder.
4. Launch the application needed for your task.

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

Add platform-specific notes for USB permissions, drivers, and expected device
names.

## Verify Communication

Add the shortest reliable check that confirms the software can see the
hardware.

