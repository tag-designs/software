#!/usr/bin/env bash
# screenshots.sh: the user manual's Tag Monitor pictures, from this page and
# its mock engine (no app, no tag).
#
#   screenshots.sh [out-dir]        (default: host/docs/src/images)
#
# Each picture is a mock scenario and tab (see app.js and mock-engine.js),
# captured by host/ui-kit/screenshot.sh at the window's opening width
# (app/tauri.conf.json). The Tag Info and base pictures use the opening
# height too; each Configuration picture is as tall as its tag type's form,
# so nothing is clipped, Run Time summary included. The forms and summaries
# come from mock-forms.js: after a change to a panel or an endurance.toml,
# rerun mock-forms.sh first. Rerun this after a change to the
# page or the mock, and check the pictures before committing.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$here/../../../docs/src/images}
shot() { "$here/../../../ui-kit/screenshot.sh" "$here/index.html" "$out/$1.png" "$2" 1100 "${3:-640}"; }

# The window, on a BitTag's (BITTAG_LE) Configuration tab (the full form).
shot tagmonitor-configuration "scenario=idle&page=config" 925
# Every other tag type's Configuration tab, at the height of its form.
shot tagmonitor-config-bitprestag  "scenario=idle&page=config&tag=BITPRESTAG" 690
shot tagmonitor-config-uiuctag     "scenario=idle&page=config&tag=UIUCTAG"    755
shot tagmonitor-config-prestag     "scenario=idle&page=config&tag=PRESTAG"    880
shot tagmonitor-config-imutag      "scenario=idle&page=config&tag=IMUTAG"     685
shot tagmonitor-config-compasstag  "scenario=idle&page=config&tag=COMPASSTAG" 515
shot tagmonitor-tag-info      "scenario=finished&page=tag"
shot tagmonitor-choose-base   "scenario=prompt-base&page=tag"
