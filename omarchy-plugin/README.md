# Parcel — parcel tracking in the Omarchy bar

A bar widget for [Omarchy](https://omarchy.org/) that keeps your
shipments in the bar: a state-colored badge for the lead parcel, and a
popup with every shipment, ETAs, expandable checkpoint timelines, and a
mini-map of each parcel's route drawn in your theme's colors.

<img src="preview.png" alt="Popup with checkpoint timeline and theme-colored route map" width="420">

The map follows the active theme — the same popup in a light theme, and
the bar in minimal mode (status icon only, toggleable from the popup):

<img src="screenshots/popup-light.png" alt="Popup in a light theme" width="360"> <img src="screenshots/bar-minimal.png" alt="Minimal bar icon with tooltip" width="360">

- **Badge**: lead parcel (your explicit selection, or the soonest
  arrival), colored by state — accent for out-for-delivery, urgent for
  exceptions, muted once delivered. Left-click opens the popup,
  right-click opens the carrier's tracking page, middle-click refreshes
  from the carrier.
- **Popup**: every shipment with carrier chip, latest status, and ETA.
  Expanding a row shows its checkpoint timeline and a route map — stops
  connected by arcs, current position highlighted, OpenStreetMap tiles
  recolored to match the active theme (light or dark, automatically).
- **Manage parcels**: choose **Add parcel**, enter a tracking number and an
  optional description, then **Add and track**. Tracking is fetched immediately.
  Expand a shipment and choose **Remove parcel** to stop tracking it. The popup
  shows progress/errors and refreshes the list when each command finishes.
- **Theme-native**: every color comes from the live Omarchy theme;
  switching themes restyles the badge, popup, and map on the spot.

## Requirements

The widget is a front-end for the
[parceltracker](https://github.com/kayleg/parceltracker-rs) CLI, which
owns the parcel list and talks to the tracking APIs. Omarchy's plugin
installer never runs code, so the CLI is not installed automatically —
if it is missing, the popup offers an **Install CLI** button that runs
the build in a floating terminal (needs the Rust toolchain), or install
it yourself:

```bash
cargo install --locked \
  --git https://github.com/kayleg/parceltracker-rs \
  --rev 8e39661bd2a80f799a5f882a99da46c9573fd399
```

The commit is pinned (and dependencies locked) so the source this
listing was reviewed against cannot change underneath it; the pin is
bumped in a new plugin release whenever the CLI is intentionally
updated. If the installed CLI is too old for the widget's add/remove
controls (it reports its command-line level as `cliApi` in
`status --json`), the popup disables them and offers **Update CLI**,
which runs the same pinned install.

Amazon (TBA…) parcels track out of the box with no API key; other
carriers (FedEx, UPS, USPS, DHL, …) need a 17track API key — run
`parceltracker setup` for a guided walkthrough.

The route map uses `curl` (geocoding and map tiles, cached under
`~/.cache/parceltracker/map`) and `imagemagick` (theme recoloring), both
present on a stock Omarchy install. Map data © OpenStreetMap
contributors, geocoding by Nominatim.

## Install

```bash
omarchy plugin add https://github.com/kayleg/omarchy-parcel.git --enable
```

Click the bar widget and choose **Add parcel**, or use the CLI:

```bash
parceltracker add <tracking-number> "New keyboard"
```

To remove the plugin:

```bash
omarchy plugin remove kayleg.parcel
```

The CLI and its data are separate: `cargo uninstall parceltracker`
removes the binary, and `~/.local/share/parceltracker/` plus
`~/.cache/parceltracker/` hold its state and caches if you want a full
cleanup.

## Settings

| Setting | Default | Effect |
|---------|---------|--------|
| `refreshIntervalSec` | 60 | How often the widget re-reads local state |
| `showLabel` | true | Lead parcel name + ETA next to the bar icon |
| `showMap` | true | Route mini-map in expanded parcel rows |
| `themedMap` | true | Recolor map tiles to the theme (off = standard OSM colors) |

## Development

The popup management controls require the CLI from this working tree
(`remove --tracking` targets an exact tracking number, including numeric ones).
Install it from the `parceltracker-rs` repository root:

```bash
cargo install --path . --locked
```

When the CLI changes, update the pinned commit above and in `install-cli.sh`
to the published CLI commit in the same plugin release. If the widget starts
using a new CLI command or flag, bump `CLI_API` in `src/jsonout.rs` and
`REQUIRED_CLI_API` in `Model.js` together.

In the add form, Enter moves from tracking number to description, then submits.
Tab / Shift+Tab moves between fields; Escape or **Cancel** closes the form.
New parcels remain saved if the initial tracking lookup fails, with the CLI's
warning shown in the popup. Long parcel lists and messages scroll within the popup.

Model logic is pure JavaScript shared with a node test suite:

```bash
node tests/model.test.js
```

Developed in the
[parceltracker-rs](https://github.com/kayleg/parceltracker-rs) repo
(`omarchy-plugin/` directory); this repo is the installable plugin
split from it.

## License

MIT
